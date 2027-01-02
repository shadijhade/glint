//! Runs a plugin's functions for Glint, and keeps the pages that they show.

mod hooks;

pub use hooks::{Found, Mark};

use super::agents;
use super::fault::{Done, Fault, Stop};
use super::files::Item;
use super::now::{self, App, Call, TIDIES, locale_of};
use super::page::{Cell as Value, Filled, Pressed, Shown, View};
use super::picture::Picture;
use super::run::{self, Later, Turns};
use super::talk::{Answered, Asking, Going, Hears, Talk};
use super::wire::written_with;
use super::words::{self, Languages};
use hooks::Searches;
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// How many states of a page are kept, for a press that was on its way while the page changed. As many searches are.
const KEPT: u64 = 16;

/// For how many milliseconds a function is waited for that the person has stopped.
const MOMENT: f64 = 1_000.0;

/// For how many milliseconds
///
/// - a page `stays` as it was drawn, as nobody could follow one that changes more often,
/// - a function `calculates` before `progress` lets in what Glint has to say,
/// - somebody who moves what is in a picture `rests` before that is drawn as it stays, and
/// - a column's function `takes` for an item, before the row stays empty.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Times {
    /// See [`Times`].
    pub stays: f64,
    /// See [`Times`].
    pub calculates: f64,
    /// See [`Times`].
    pub rests: f64,
    /// See [`Times`].
    pub takes: f64,
}

impl Times {
    /// Those of a test, which sees each state of a page, however short it is there.
    #[must_use]
    pub fn at_once() -> Self {
        Self {
            stays: 0.0,
            calculates: 0.0,
            rests: 0.0,
            ..Self::default()
        }
    }
}

impl Default for Times {
    fn default() -> Self {
        Self {
            stays: 100.0,
            calculates: 50.0,
            rests: 200.0,
            takes: 10_000.0,
        }
    }
}

/// A function that shows a page: for a command, for a file, or for a place of the plugin's own.
pub type Shows = Rc<dyn Fn(Stay) -> Going<Done<Option<View>>>>;

/// A function that Glint asks for something about `T`, which comes to an `A`.
type Asks<T, A> = Rc<dyn Fn(T) -> Going<Done<A>>>;

/// What marks the items in a folder, by their names there. It is told whether Glint asks for the rest of them ([`MORE`]).
type Marks = Asks<(Item, bool), Vec<(String, Mark)>>;

/// A mark for this name, which no file can have, says that there are more marks to come than the answer has. Glint shows those
/// and asks again at once, for as long as each answer has more than the last.
pub const MORE: &str = "*";

/// What draws the picture that stands for an item, in so many pixels.
type Draws = Asks<(Item, u32), Option<Picture>>;

/// What the plugin is: its functions, by the names that `plugin.json` calls them.
#[derive(Default)]
pub struct Plugin {
    /// What shows each of its places.
    places: HashMap<&'static str, Shows>,
    /// What does each of its commands.
    commands: HashMap<&'static str, Shows>,
    /// What shows each of the files that it has a preview for.
    previews: HashMap<&'static str, Shows>,
    /// What each of its columns has for an item.
    columns: HashMap<&'static str, Asks<Item, Value>>,
    /// The marks of what is in a folder.
    marks: HashMap<&'static str, Marks>,
    /// The picture that stands for an item.
    thumbnails: HashMap<&'static str, Draws>,
    /// What it finds for a text.
    searches: HashMap<&'static str, Asks<String, Vec<Found>>>,
    /// What it says in other languages.
    languages: Languages,
    /// What is called once Glint has said what it is.
    begins: Option<fn(&App)>,
}

impl Plugin {
    /// With what it says in other languages.
    #[must_use]
    pub fn speaks(mut self, languages: Languages) -> Self {
        self.languages = languages;
        self
    }

    /// `begins` is called once Glint has said what it is, and in which language it speaks.
    #[must_use]
    pub fn begins(mut self, begins: fn(&App)) -> Self {
        self.begins = Some(begins);
        self
    }

    /// With a preview that `shows` a file. It is the only one of [`Stay::items`].
    #[must_use]
    pub fn preview<F>(mut self, name: &'static str, shows: impl Fn(Stay) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Option<View>>> + 'static,
    {
        self.previews.insert(name, Rc::new(move |stay| Box::pin(shows(stay))));
        self
    }

    /// With a column that has what `value` says of an item. Where that fails or takes too long, the row stays empty.
    #[must_use]
    pub fn column<F>(mut self, name: &'static str, value: impl Fn(Item) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Value>> + 'static,
    {
        self.columns.insert(name, Rc::new(move |item| Box::pin(value(item))));
        self
    }

    /// With `marks` for what is in a folder, by the names there.
    #[must_use]
    pub fn marks<F>(mut self, name: &'static str, marks: impl Fn(Item) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Vec<(String, Mark)>>> + 'static,
    {
        let marks: Marks = Rc::new(move |(folder, _)| Box::pin(marks(folder)));
        self.marks.insert(name, marks);
        self
    }

    /// With `marks` for what is in a folder where that can take longer than somebody wants to wait for the first of them. It
    /// is also told whether Glint asks for the rest when one of its answers has a mark for [`MORE`], as it does from 1.4 on.
    #[must_use]
    pub fn marks_in_parts<F>(mut self, name: &'static str, marks: impl Fn(Item, bool) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Vec<(String, Mark)>>> + 'static,
    {
        let marks: Marks = Rc::new(move |(folder, asks_again)| Box::pin(marks(folder, asks_again)));
        self.marks.insert(name, marks);
        self
    }

    /// With the picture that `draws` gives for an item, which is to have so many pixels at its longer side.
    #[must_use]
    pub fn thumbnail<F>(mut self, name: &'static str, draws: impl Fn(Item, u32) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Option<Picture>>> + 'static,
    {
        let draws: Draws = Rc::new(move |(item, size)| Box::pin(draws(item, size)));
        self.thumbnails.insert(name, draws);
        self
    }

    /// With what `finds` something for what the person types in Ctrl+K.
    #[must_use]
    pub fn search<F>(mut self, name: &'static str, finds: impl Fn(String) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Vec<Found>>> + 'static,
    {
        self.searches.insert(name, Rc::new(move |text| Box::pin(finds(text))));
        self
    }

    /// With a place that `shows` makes the page of.
    #[must_use]
    pub fn place<F>(mut self, name: &'static str, shows: impl Fn(Stay) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Option<View>>> + 'static,
    {
        self.places.insert(name, Rc::new(move |stay| Box::pin(shows(stay))));
        self
    }

    /// With a command that `does` it.
    #[must_use]
    pub fn command<F>(mut self, name: &'static str, does: impl Fn(Stay) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Option<View>>> + 'static,
    {
        self.commands.insert(name, Rc::new(move |stay| Box::pin(does(stay))));
        self
    }
}

/// A plugin that Glint talks to.
pub struct Served {
    talk: Rc<Talk>,
    plugin: Plugin,
    times: Times,
    /// Notes what went wrong, for who writes the plugin.
    log: Rc<dyn Fn(&Fault)>,
    /// What went wrong last.
    logged: RefCell<Option<Fault>>,
    /// The pages of the commands that somebody waits for or looks at, by their numbers.
    pages: RefCell<HashMap<u64, Rc<Page>>>,
    /// What the last searches found that does something when it is chosen.
    searches: Searches,
    /// What the pages offer to agents, by the pages' numbers.
    offers: agents::Offers,
    /// The numbers of the pages that go on out of sight.
    unseen: Rc<RefCell<HashSet<u64>>>,
}

impl Served {
    /// Serves `plugin` over `talk`, which is the conversation with Glint from now on.
    pub fn new(talk: &Rc<Talk>, plugin: Plugin, times: Times, log: impl Fn(&Fault) + 'static) -> Rc<Self> {
        let log: Rc<dyn Fn(&Fault)> = Rc::new(log);
        now::connect_log(Rc::clone(&log));
        let served = Rc::new(Self {
            talk: Rc::clone(talk),
            plugin,
            times,
            log,
            logged: RefCell::new(None),
            pages: RefCell::default(),
            searches: Searches::default(),
            offers: Rc::default(),
            unseen: Rc::default(),
        });
        talk.serve(Rc::clone(&served) as Rc<dyn Hears>);
        now::connect(Rc::clone(talk));
        words::speak(served.plugin.languages);
        agents::connect(Rc::clone(&served.offers));
        served
    }

    /// Logs a `fault`, unless that is the last one still, on its way through another function.
    fn notes(&self, fault: &Fault) {
        if self.logged.borrow().as_ref() != Some(fault) {
            (self.log)(fault);
        }
        *self.logged.borrow_mut() = Some(fault.clone());
    }

    async fn does(self: Rc<Self>, method: String, params: Json, asking: Asking) -> Done<Option<Answered>> {
        let Asking { id, stop, .. } = asking;
        let page = || params.get("page").and_then(Json::as_u64).unwrap_or(0);
        match method.as_str() {
            "start" => {
                let text =
                    |key: &str, without: &str| params.get(key).and_then(Json::as_str).unwrap_or(without).to_owned();
                let app = App {
                    version: text("glint", ""),
                    language: text("language", "en"),
                    is_right_to_left: params.get("isRightToLeft").and_then(Json::as_bool).unwrap_or(false),
                    region: text("region", "en-US"),
                    locale: locale_of(&text("region", "en-US"), &text("calendar", ""), &text("hourCycle", "")),
                    decimal: text("decimal", "."),
                    group: text("group", ","),
                };
                if let Some(begins) = self.plugin.begins {
                    begins(&app);
                }
                now::set_app(app);
                Ok(None)
            }
            "ping" => Ok(None),
            "command" | "place" | "preview" => {
                let functions = match method.as_str() {
                    "command" => &self.plugin.commands,
                    "place" => &self.plugin.places,
                    _ => &self.plugin.previews,
                };
                let show = named(functions, &params, &format!("{method}s"))?;
                self.shows(show, &params, id, stop).await.map(|()| None)
            }
            "found" => {
                let show = self.searches.chosen(&params)?;
                self.shows(show, &params, id, stop).await.map(|()| None)
            }
            "columns" => self.fills(&params, &stop).await.map(Some),
            "marks" => {
                let marks = named(&self.plugin.marks, &params, "marks")?;
                hooks::marked(marks, &params).await.map(Some)
            }
            "thumbnail" => {
                let draws = named(&self.plugin.thumbnails, &params, "thumbnails")?;
                hooks::drawn(draws, &params).await
            }
            "search" => {
                let finds = named(&self.plugin.searches, &params, "search")?;
                self.searches.finds(finds, &params, id).await.map(Some)
            }
            "press" => {
                let pressed = self.pages.borrow().get(&page()).cloned();
                match pressed {
                    Some(pressed) => pressed.press(&params, stop).await.map(|()| None),
                    None => Ok(None),
                }
            }
            "tool" => {
                let number = page();
                let Some(page) = self.pages.borrow().get(&number).cloned() else {
                    return Err(Fault::Said("The page is closed".into()));
                };
                let offer = self.offers.borrow().get(&number).cloned();
                let signal = stop.clone();
                let uses = async move { agents::used(offer, &params, &signal).await };
                page.tool(uses, stop).await.map(Some)
            }
            "agents" => {
                let number = page();
                let offer = self.offers.borrow().get(&number).cloned();
                let Some(offer) = offer else { return Ok(None) };
                let here = params.get("here").cloned().unwrap_or(Json::Null);
                *offer.here.borrow_mut() = Some(here.clone());
                let (changes, page) = (offer.changes.clone(), self.pages.borrow().get(&number).cloned());
                if let (Some(changes), Some(page)) = (changes, page) {
                    page.aside(async move { changes(here).await }, stop).await?;
                }
                Ok(None)
            }
            "closed" => {
                let number = page();
                let page = self.pages.borrow_mut().remove(&number);
                self.offers.borrow_mut().remove(&number);
                self.unseen.borrow_mut().remove(&number);
                if let Some(page) = page {
                    page.ends().await;
                }
                Ok(None)
            }
            _ => Err(Fault::broken(format!(
                "Glint asks for \"{method}\", which isn't known here"
            ))),
        }
    }

    /// Has the function `show` do what a command is for, or show a page of the plugin's own.
    async fn shows(&self, show: Shows, params: &Json, id: u64, stop: Stop) -> Done {
        stop.check()?;
        let unseen = Rc::clone(&self.unseen);
        let is_in_sight = move || !unseen.borrow().contains(&id);
        let page = Page::new(&self.talk, id, stop.clone(), self.times, is_in_sight);
        self.pages.borrow_mut().insert(id, Rc::clone(&page));
        let stay = Stay {
            page: Rc::clone(&page),
            signal: stop.clone(),
            items: items_in(params),
        };
        let shown = Rc::clone(&page);
        let does = async move {
            if let Some(view) = show(stay).await? {
                shown.show(Some(view))?;
            }
            Ok(())
        };
        let end = page.runs(does, &stop).await;
        page.settles(end)
    }
}

impl Hears for Served {
    fn asked(self: Rc<Self>, method: String, params: Json, asking: Asking) -> Going<Done<Option<Answered>>> {
        const ON_PAGE: [&str; 3] = ["press", "tool", "agents"];
        const SHOW: [&str; 4] = ["command", "preview", "place", "found"];
        let page = if ON_PAGE.contains(&method.as_str()) {
            params.get("page").and_then(Json::as_u64)
        } else {
            SHOW.contains(&method.as_str()).then_some(asking.id)
        };
        let stop = asking.stop.clone();
        let call = Call {
            signal: Some(stop.clone()),
            owner: Some(page.unwrap_or(asking.id)),
            page,
            is_press: method == "press",
            tidies: Rc::default(),
        };
        let served = Rc::clone(&self);
        Box::pin(now::within(call, async move {
            let end = Rc::clone(&served).does(method, params, asking).await;
            if let Err(fault) = &end
                && !stop.is_stopped()
                && *fault != Fault::Stopped
            {
                served.notes(fault);
            }
            end
        }))
    }

    /// Glint tells that a page has come into sight, or that the person doesn't see it any more.
    fn told(&self, method: &str, params: &Json) {
        if method != "sight" {
            return;
        }
        let Some(page) = params.get("page").and_then(Json::as_u64) else {
            return;
        };
        // The page can have yet to come.
        if params.get("isInSight").and_then(Json::as_bool).unwrap_or(false) {
            self.unseen.borrow_mut().remove(&page);
        } else {
            self.unseen.borrow_mut().insert(page);
        }
    }
}

/// What every function gets that shows something.
#[derive(Clone)]
pub struct Stay {
    page: Rc<Page>,
    /// Stops when the page is closed.
    pub signal: Stop,
    /// The files that a command is for, or the one that a preview shows.
    pub items: Vec<Item>,
}

impl Stay {
    /// The file that a preview shows, or the first one that a command is for.
    ///
    /// # Errors
    ///
    /// When there is none: a place has no files.
    pub fn item(&self) -> Done<Item> {
        let first = self.items.first().cloned();
        first.ok_or_else(|| Fault::broken("This is for no file"))
    }

    /// The number of the page.
    #[must_use]
    pub fn page(&self) -> u64 {
        self.page.id
    }

    /// Whether the person sees the page.
    #[must_use]
    pub fn is_in_sight(&self) -> bool {
        (self.page.is_in_sight)()
    }

    /// Shows what `view` makes.
    ///
    /// # Errors
    ///
    /// When there is more on it than a page can have, or nobody waits for it any more.
    pub fn show(&self, view: View) -> Done {
        self.page.show(Some(view))
    }

    /// Shows once more what the last view makes: something that it shows has changed.
    ///
    /// # Errors
    ///
    /// As [`Self::show`].
    pub fn renew(&self) -> Done {
        self.page.show(None)
    }

    /// The same for news that come many at a time while somebody reads the page: it is drawn anew for them only once in so many
    /// `milliseconds`. Whether it is now.
    ///
    /// # Errors
    ///
    /// As [`Self::show`].
    pub fn renew_once_in(&self, milliseconds: f64) -> Done<bool> {
        self.page.renews_once_in(milliseconds)
    }

    /// Says how far the function is that runs: `done` of `of`, or only a `text` for what is under way.
    ///
    /// # Errors
    ///
    /// [`Fault::Stopped`] when nobody waits for it any more.
    pub async fn progress(&self, done: Option<(f64, f64)>, text: Option<&str>) -> Done {
        let mut far = Map::new();
        if let Some((done, of)) = done {
            far.insert("done".into(), json!(done));
            far.insert("of".into(), json!(of));
        }
        if let Some(text) = text {
            far.insert("text".into(), json!(text));
        }
        self.page.progress(far).await
    }

    /// Tells the person something in a corner of the window.
    pub fn notify(&self, text: &str) {
        self.page.tell("notify", json!({ "text": text }));
    }

    /// Opens a file, a folder or a web address.
    ///
    /// # Errors
    ///
    /// When Glint can't.
    pub async fn open(&self, what: &str) -> Done {
        let is_address = ["http:", "https:"].iter().any(|scheme| {
            what.get(..scheme.len())
                .is_some_and(|begins| begins.eq_ignore_ascii_case(scheme))
        });
        if is_address {
            return self.page.ask("visit", json!({ "address": what })).await;
        }
        self.page.ask("open", json!({ "path": what })).await
    }

    /// Shows where a file is.
    ///
    /// # Errors
    ///
    /// When Glint can't.
    pub async fn reveal(&self, path: &str) -> Done {
        self.page.ask("reveal", json!({ "path": path })).await
    }

    /// Copies a text.
    ///
    /// # Errors
    ///
    /// When Glint can't.
    pub async fn copy(&self, text: &str) -> Done {
        self.page.ask("copy", json!({ "text": text })).await
    }

    /// Has Glint close the page.
    pub fn close(&self) {
        self.page.tell("close", json!({}));
    }
}

/// What the plugin said last that is in a field or ticked in a list, and what it knows to be there.
#[derive(Clone, PartialEq)]
struct Known<T> {
    says: T,
    knows: T,
}

/// What a command shows, and what is called there.
struct Page {
    talk: Rc<Talk>,
    id: u64,
    /// Says whether the person sees it.
    is_in_sight: Box<dyn Fn() -> bool>,
    /// What stops each function that was called for this page.
    stops: RefCell<Vec<Stop>>,
    /// What makes the page, once it shows something.
    view: RefCell<Option<View>>,
    /// The number of its state now, and the last ones there were, by their numbers.
    version: Cell<u64>,
    states: RefCell<BTreeMap<u64, Rc<RefCell<Shown>>>>,
    /// What the plugin said last that is in each field, and what it knows to be there, by the fields' ids.
    fields: RefCell<BTreeMap<String, Known<Json>>>,
    /// The same of what is ticked among tiles, by how those look.
    lists: RefCell<BTreeMap<String, Known<Vec<u8>>>>,
    /// The ends of the functions that run.
    running: RefCell<Vec<Later<()>>>,
    /// One press after another, and the same of what agents have called.
    before: Turns,
    tools: Turns,
    /// When `progress` last let in what Glint has to say, and for how long a function calculates before it does.
    rested: Cell<f64>,
    calculates: f64,
    /// How long a page stays as it was drawn, and when it was drawn anew for news that come many at a time.
    stays: f64,
    renewed: Cell<Option<f64>>,
    /// Has Glint draw the page, and how far the function is that runs.
    draws: Paced,
    tells: Paced,
    far: RefCell<Map<String, Json>>,
    /// Whether the person is moving what is in a picture, and after how long without that they rest.
    is_moving: Cell<bool>,
    rests: f64,
    timer: RefCell<Option<Stop>>,
}

impl Page {
    fn new(talk: &Rc<Talk>, id: u64, stop: Stop, times: Times, is_in_sight: impl Fn() -> bool + 'static) -> Rc<Self> {
        Rc::new_cyclic(|page: &Weak<Self>| {
            let (draws, tells) = (page.clone(), page.clone());
            Self {
                talk: Rc::clone(talk),
                id,
                is_in_sight: Box::new(is_in_sight),
                stops: RefCell::new(vec![stop]),
                view: RefCell::new(None),
                version: Cell::new(0),
                states: RefCell::default(),
                fields: RefCell::default(),
                lists: RefCell::default(),
                running: RefCell::default(),
                before: Turns::default(),
                tools: Turns::default(),
                rested: Cell::new(run::now()),
                calculates: times.calculates,
                stays: times.stays,
                renewed: Cell::new(None),
                draws: Paced::new(times.stays, move || draws.upgrade().map_or(Ok(()), |page| page.draw())),
                tells: Paced::new(times.stays, move || {
                    if let Some(page) = tells.upgrade() {
                        let far = page.far.borrow().clone();
                        page.tell("progress", Json::Object(far));
                    }
                    Ok(())
                }),
                far: RefCell::default(),
                is_moving: Cell::new(false),
                rests: times.rests,
                timer: RefCell::new(None),
            }
        })
    }

    /// Shows what `view` makes, or once more what the last one did.
    fn show(&self, view: Option<View>) -> Done {
        now::check()?;
        if let Some(view) = view {
            *self.view.borrow_mut() = Some(view);
        }
        self.draws.asks()
    }

    fn renews_once_in(&self, milliseconds: f64) -> Done<bool> {
        let now = run::now();
        // A test sees each state of a page.
        let is_read = self.stays > 0.0 && self.renewed.get().is_some_and(|last| now - last < milliseconds);
        if !is_read {
            self.renewed.set(Some(now));
            self.show(None)?;
        }
        Ok(!is_read)
    }

    /// A function has come to this `end`, and nobody waits for more of it. What it has done is to be seen, also when it failed.
    /// Where that can't be shown, the person hears why.
    fn settles(&self, end: Done) -> Done {
        self.tells.drops();
        self.draws.does().and(end)
    }

    /// Does what the person did on the page. One thing after another: a function never finds another one halfway.
    async fn press(self: &Rc<Self>, params: &Json, stop: Stop) -> Done {
        self.stops.borrow_mut().push(stop.clone());
        let is_move = params.get("by").is_some_and(|by| !by.is_null());
        if is_move && let Some(timer) = self.timer.take() {
            timer.stop();
        }
        let _turn = self.before.turn().await;
        self.is_moving.set(self.is_moving.get() || is_move);
        // The page can have changed since. What counts is what the person saw.
        let version = params.get("version").and_then(Json::as_u64).unwrap_or(0);
        let state = {
            let states = self.states.borrow();
            states
                .get(&version)
                .or_else(|| states.get(&self.version.get()))
                .cloned()
        };
        let end = match state {
            Some(state) => self.runs(self.does(params, state, stop.clone()), &stop).await,
            None => Ok(()),
        };
        let end = self.settles(end);
        if is_move {
            self.rest();
        }
        end
    }

    /// Has a tool do something for an agent, one after another. It doesn't wait for what the person has pressed: that
    /// can be what waits for the agent.
    async fn tool<T>(self: &Rc<Self>, does: impl Future<Output = Done<T>>, stop: Stop) -> Done<T> {
        let in_turn = async {
            let _turn = self.tools.turn().await;
            stop.check()?;
            does.await
        };
        self.aside(in_turn, stop.clone()).await
    }

    /// Does something beside what the person has pressed, and shows what has come of it.
    async fn aside<T>(self: &Rc<Self>, does: impl Future<Output = Done<T>>, stop: Stop) -> Done<T> {
        self.stops.borrow_mut().push(stop.clone());
        let end = self.runs(does, &stop).await;
        self.draws.asks()?;
        end
    }

    /// Draws the page as it stays, once the person hasn't moved anything for a moment.
    fn rest(self: &Rc<Self>) {
        let page = Rc::clone(self);
        let rests = move || {
            page.is_moving.set(false);
            if let Err(fault) = page.draws.asks() {
                eprintln!("{fault}");
            }
        };
        if self.rests > 0.0 {
            let dropped = Stop::new();
            *self.timer.borrow_mut() = Some(dropped.clone());
            let wait = self.rests;
            run::spawn(async move {
                run::sleep(wait).await;
                if !dropped.is_stopped() {
                    rests();
                }
            });
        } else {
            rests();
        }
    }

    /// Calls what `does` something for the page, until that has ended or a moment after `signal` has stopped it: it
    /// may wait there for what never comes.
    async fn runs<T>(&self, does: impl Future<Output = Done<T>>, signal: &Stop) -> Done<T> {
        let end = Later::new();
        self.running.borrow_mut().push(end.clone());
        let tidies = now::call().map(|call| Rc::clone(&call.tidies));
        let late = async {
            signal.stopped().await;
            run::sleep(MOMENT).await;
            let cleared = async {
                let waits = tidies.map(|tidies| tidies.borrow().clone()).unwrap_or_default();
                for tidy in waits {
                    tidy.seen().await;
                }
            };
            run::first_of(cleared, run::sleep(TIDIES)).await;
            Err(Fault::Stopped)
        };
        let came = run::first_of(does, late).await;
        end.give(());
        self.running.borrow_mut().retain(|other| !other.is_there());
        came
    }

    /// Tells the plugin what is filled in and ticked in this `state` of the page, and calls what was pressed there.
    async fn does(&self, params: &Json, state: Rc<RefCell<Shown>>, signal: Stop) -> Done {
        let empty = Map::new();
        let fields = params.get("fields").and_then(Json::as_object).unwrap_or(&empty);
        for (id, held) in fields {
            signal.check()?;
            self.changed(id, held, &state).await?;
        }
        let picked = params.get("picked").and_then(Json::as_object).unwrap_or(&empty);
        for (id, numbers) in picked {
            signal.check()?;
            self.ticked(id, &numbers_in(numbers), &state).await?;
        }
        signal.check()?;
        let name = params.get("press").and_then(Json::as_str).unwrap_or_default();
        let pressed = state.borrow().functions.get(name).cloned();
        if let Some(pressed) = pressed {
            let filled = {
                let state = state.borrow();
                let fields = fields.iter().filter(|(id, _)| state.fields.contains_key(*id));
                let picked = picked.iter().filter(|(id, _)| state.lists.contains_key(*id));
                Filled {
                    fields: fields.map(|(id, held)| (id.clone(), held.clone())).collect(),
                    picked: picked.map(|(id, numbers)| (id.clone(), numbers_in(numbers))).collect(),
                }
            };
            pressed(Pressed {
                row: params
                    .get("row")
                    .and_then(Json::as_u64)
                    .and_then(|row| usize::try_from(row).ok()),
                order: params.get("order").map(numbers_in),
                by: params.get("by").cloned().unwrap_or(Json::Null),
                items: items_in(params),
                filled,
            })
            .await?;
        }
        Ok(())
    }

    /// Nobody sees it any more. Done once its functions have ended.
    async fn ends(&self) {
        *self.view.borrow_mut() = None;
        if let Some(timer) = self.timer.take() {
            timer.stop();
        }
        self.draws.drops();
        self.tells.drops();
        let stops = self.stops.borrow().clone();
        for stop in stops {
            stop.stop();
        }
        let running = self.running.borrow().clone();
        for end in running {
            end.seen().await;
        }
        // What the page can call has this page itself in it, by way of the `Stay` that all functions get.
        self.states.borrow_mut().clear();
    }

    /// Calls the function for a change of the field `id`, unless the plugin knows already that this is `held` there.
    /// What the person left as it was in this `state` of the page is no change, whatever the plugin says there by now.
    async fn changed(&self, id: &str, held: &Json, state: &Rc<RefCell<Shown>>) -> Done {
        let field = self.fields.borrow().get(id).cloned();
        let (says, change) = match state.borrow().fields.get(id) {
            Some(said) => (Some(said.says.clone()), said.change.clone()),
            None => (None, None),
        };
        let (Some(field), Some(change)) = (field, change) else {
            return Ok(());
        };
        let is_left = says
            .as_ref()
            .is_some_and(|says| is_same(says, held) && !is_same(&field.says, says));
        if !is_same(&field.knows, held) && !is_left {
            change(held.clone()).await?;
            if let Some(field) = self.fields.borrow_mut().get_mut(id) {
                field.knows = held.clone();
            }
        }
        Ok(())
    }

    /// Calls the function for other ticks in the list `id`, unless the plugin knows already that these rows have one,
    /// or the person left them as they were.
    async fn ticked(&self, id: &str, numbers: &[usize], state: &Rc<RefCell<Shown>>) -> Done {
        let list = self.lists.borrow().get(id).cloned();
        let (looks, said, change) = {
            let state = state.borrow();
            let Some(listed) = state.lists.get(id) else {
                return Ok(());
            };
            let said = state.looks_of(id, listed.says.as_deref());
            (state.looks_of(id, Some(numbers)), said, listed.change.clone())
        };
        let (Some(list), Some(change)) = (list, change) else {
            return Ok(());
        };
        let is_left = looks == said && list.says != said;
        if list.knows != looks && !is_left {
            change(numbers.to_vec()).await?;
            if let Some(list) = self.lists.borrow_mut().get_mut(id) {
                list.knows = looks;
            }
        }
        Ok(())
    }

    /// Has Glint draw the page as it is now, if it isn't as it was.
    fn draw(&self) -> Done {
        let Some(view) = self.view.borrow().clone() else {
            return Ok(());
        };
        let mut state = Shown::of(&view, self.is_moving.get())?;
        let fields = state.fields.iter().map(|(id, said)| {
            let known = self.fields.borrow().get(id).cloned();
            let goes_on = known
                .filter(|known| is_same(&known.says, &said.says))
                .unwrap_or_else(|| Known {
                    says: said.says.clone(),
                    knows: said.says.clone(),
                });
            (id.clone(), goes_on)
        });
        let fields: BTreeMap<String, Known<Json>> = fields.collect();
        *self.fields.borrow_mut() = fields;
        // Where only one can be ticked and the person has taken that away, the plugin can have it back.
        let mut is_back = false;
        let mut lists = BTreeMap::new();
        for (id, listed) in state.lists.iter().filter(|(_, listed)| listed.change.is_some()) {
            let known = self.lists.borrow().get(id).cloned();
            let looks = state.looks_of(id, listed.says.as_deref());
            let comes_back = listed.is_one && !looks.is_empty() && known.as_ref().is_some_and(|k| k.knows.is_empty());
            is_back = is_back || comes_back;
            let goes_on = known
                .filter(|known| !comes_back && known.says == looks)
                .unwrap_or_else(|| Known {
                    says: looks.clone(),
                    knows: looks,
                });
            lists.insert(id.clone(), goes_on);
        }
        *self.lists.borrow_mut() = lists;
        let before = self.states.borrow().get(&self.version.get()).cloned();
        let is_like = before.as_ref().is_some_and(|before| state.is_like(&before.borrow()));
        if is_back || !is_like {
            if let Some(before) = before {
                before.borrow_mut().ages();
            }
            let version = self.version.get() + 1;
            self.version.set(version);
            if let Some(old) = version.checked_sub(KEPT) {
                self.states.borrow_mut().remove(&old);
            }
            let about = [("page", self.id), ("version", version)];
            let about = about.into_iter().map(|(key, number)| (key.to_owned(), json!(number)));
            let text = state.text.as_deref().unwrap_or_default();
            let params = written_with(&about.collect(), &[("shown", text)]);
            let pictures: Arc<[u8]> = std::mem::take(&mut state.pictures).into();
            self.talk.tell_written("show", params, Arc::clone(&pictures))?;
            state.pictures = pictures.to_vec();
        }
        self.states
            .borrow_mut()
            .insert(self.version.get(), Rc::new(RefCell::new(state)));
        Ok(())
    }

    async fn progress(&self, far: Map<String, Json>) -> Done {
        *self.far.borrow_mut() = far;
        self.tells.asks()?;
        if run::now() - self.rested.get() >= self.calculates {
            run::pause().await;
            self.rested.set(run::now());
        }
        now::check()
    }

    fn tell(&self, method: &str, params: Json) {
        let mut said = Map::new();
        said.insert("page".into(), json!(self.id));
        if let Json::Object(params) = params {
            said.extend(params);
        }
        if let Err(fault) = self.talk.tell(method, Json::Object(said), Arc::from([])) {
            eprintln!("{fault}");
        }
    }

    async fn ask(&self, method: &str, params: Json) -> Done {
        let mut said = Map::new();
        said.insert("page".into(), json!(self.id));
        if let Json::Object(params) = params {
            said.extend(params);
        }
        now::ask(method, Json::Object(said)).await.map(|_| ())
    }
}

/// The function that the plugin has by the name in `params` among its functions of this `kind`.
fn named<F: Clone>(functions: &HashMap<&'static str, F>, params: &Json, kind: &str) -> Done<F> {
    let name = params.get("name").and_then(Json::as_str).unwrap_or_default();
    let function = functions.get(name).cloned();
    function.ok_or_else(|| Fault::broken(format!("The plugin has no function \"{name}\" among its `{kind}`")))
}

/// The items that Glint says something is for.
fn items_in(params: &Json) -> Vec<Item> {
    let items = params.get("items").and_then(Json::as_array).into_iter().flatten();
    items.map(Item::read).collect()
}

/// The numbers in the list that is `written` so.
fn numbers_in(written: &Json) -> Vec<usize> {
    let numbers = written.as_array().into_iter().flatten().filter_map(Json::as_u64);
    numbers.filter_map(|number| usize::try_from(number).ok()).collect()
}

/// Whether Glint would tell `a` as `b`: a number is the same however it is written.
#[expect(clippy::float_cmp, reason = "the same number, and not one that is close to it")]
fn is_same(a: &Json, b: &Json) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// What is done whenever somebody asks for it, but not twice within `rests` milliseconds: then it is done once at
/// their end, for all that have asked.
struct Paced {
    held: Rc<PacedHeld>,
}

struct PacedHeld {
    rests: f64,
    does: Box<dyn Fn() -> Done>,
    done: Cell<f64>,
    timer: RefCell<Option<Stop>>,
}

impl Paced {
    fn new(rests: f64, does: impl Fn() -> Done + 'static) -> Self {
        Self {
            held: Rc::new(PacedHeld {
                rests,
                does: Box::new(does),
                done: Cell::new(f64::NEG_INFINITY),
                timer: RefCell::new(None),
            }),
        }
    }

    /// Does it now or in a while. Only what fails now can be told to whoever has asked.
    fn asks(&self) -> Done {
        let left = self.held.done.get() + self.held.rests - run::now();
        if left <= 0.0 {
            return self.does();
        }
        if self.held.timer.borrow().is_none() {
            let dropped = Stop::new();
            *self.held.timer.borrow_mut() = Some(dropped.clone());
            let held = Rc::downgrade(&self.held);
            run::spawn(async move {
                run::sleep(left).await;
                if !dropped.is_stopped()
                    && let Some(held) = held.upgrade()
                    && let Err(fault) = (Self { held }).does()
                {
                    eprintln!("{fault}");
                }
            });
        }
        Ok(())
    }

    /// Does it now.
    fn does(&self) -> Done {
        self.drops();
        let end = (self.held.does)();
        self.held.done.set(run::now());
        end
    }

    /// Whoever has asked doesn't wait for it any more.
    fn drops(&self) {
        if let Some(timer) = self.held.timer.take() {
            timer.stop();
        }
    }
}

#[cfg(test)]
mod tests;
