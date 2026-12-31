//! Plugins for tests, over a glint-core that is played: what it says of a plugin's files is always the same, and a
//! plugin's code does what the test has it do.

use super::{Answer, Backend, Came, Cells, Fut, Leads, Marks, Opens, Session, init_with, look_again};
use crate::components::settings::Fetch;
use crate::core_bridge::CallError;
use crate::kit::prelude::*;
use crate::testing::{self, page_of};
use crate::{core_bridge, persistence};
use glint_core::host::async_runtime::JoinError;
use glint_core::host::ipc::Channel;
use glint_core::plugins::{
    self as core, Act, AskedLook, Drawn, Error, Event, Frame, News, Question, Shows, Stopped, Usable, Wish,
};
use glint_core::thumbs::Thumbnail;
use glint_core::tools::ENGINE_SIZE;
use glint_model::custom::Target;
use glint_model::plugins::page::{Page, Progress};
use glint_model::plugins::picture::Picture;
use glint_model::plugins::value::Tone;
use glint_model::plugins::wire::Press;
use glint_model::plugins::{Agreed, Mark, Plugin};
use glint_model::store::AppState;
use gpui_kit::VisualTestContext;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::future::ready;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Where every plugin's files are said to be.
pub(crate) const FOLDER: &str = r"C:\Data\plugins\picture-tools";

/// What no code has a right to, and an item that is gone.
const NOBODYS: &str = r"C:\Windows";
pub(crate) const GONE: &str = r"C:\Data\gone.txt";

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The plugins that there are, and what was asked of them.
pub(crate) struct Fake {
    plugins: Mutex<BTreeMap<String, Plugin>>,
    /// The icons in the folders of those that have one, by their ids.
    pub(crate) icons: Mutex<HashMap<String, Vec<u8>>>,
    /// The fingerprint of the files of each.
    pub(crate) files: Mutex<&'static str>,
    /// Whether some of the files came from the internet.
    pub(crate) is_downloaded: AtomicBool,
    /// Whether what runs their code is here.
    pub(crate) has_engine: AtomicBool,
    /// Who waits for that, while it is on its way.
    engine: Mutex<Option<Fetching>>,
    /// What was asked to run, and with which files allowed.
    asked: Mutex<Vec<(String, Option<String>)>>,
    /// No plugin's files are read before there is something in it, while there is one.
    pub(crate) reads: Mutex<Option<async_channel::Receiver<()>>>,
    /// The code that runs, or did, for one call after another.
    pub(crate) codes: Mutex<Vec<Arc<Code>>>,
    /// What waits for an answer without a page, in the order it was asked in.
    pub(crate) lists: Mutex<VecDeque<Asked>>,
}

/// A call without a page. What nobody answers is a failure.
pub(crate) enum Asked {
    /// The thumbnail of this file, for a tile with so many pixels each way.
    Thumbnail(PathBuf, u32, Sends<Option<Thumbnail>>),
    /// These columns of these items.
    Columns(Vec<String>, Vec<PathBuf>, Sends<Cells>),
    /// The marks in this folder.
    Marks(PathBuf, Sends<Marks>),
    /// What there is for this text in the search of this name.
    Search(String, String, Sends<Option<Vec<Answer>>>),
    /// Which of these names, in the order of the alphabet, lie around these items.
    Around(Vec<PathBuf>, Vec<String>, async_channel::Sender<HashSet<String>>),
}

/// Answers a call.
pub(crate) type Sends<T> = async_channel::Sender<Result<T, Error>>;

/// A download of what runs the code: what hears how far it is, and how it ends.
struct Fetching {
    progress: async_channel::Sender<Fetch>,
    ends: async_channel::Sender<Result<(), CallError>>,
}

/// The code of a plugin that runs for one call.
pub(crate) struct Code {
    events: Channel<Event>,
    pub(crate) news: Mutex<News>,
    /// What it asks the person for.
    pub(crate) wishes: Mutex<VecDeque<Wish>>,
    /// What it asks about the look.
    pub(crate) looks: Mutex<VecDeque<AskedLook>>,
    /// How many pages it has shown.
    shown: AtomicU64,
    pressed: Mutex<Vec<Pressed>>,
    /// The files that were dropped on a page last.
    dropped: Mutex<Vec<PathBuf>>,
    /// The items on its pages that the person had something done with.
    acts: Mutex<Vec<(Act, String)>>,
    /// Whether it has done something that would be done twice if it began again.
    pub(crate) has_acted: AtomicBool,
    /// The agent that is at work for it.
    pub(crate) at_work: Mutex<Option<&'static str>>,
    /// Whether its page is in sight, as often as it heard of that.
    pub(crate) sights: Mutex<Vec<bool>>,
    is_over: AtomicBool,
    /// The items it runs for.
    pub(crate) targets: Arc<[Target]>,
}

/// What was pressed, and what tells whoever waits for it how it ended.
struct Pressed {
    press: Press,
    ends: async_channel::Sender<Result<(), Stopped>>,
}

/// Glint's end of it.
struct Running(Arc<Code>);

/// Plugins of these ids, with these manifests.
pub(crate) fn fake(plugins: &[(&str, &str)]) -> Arc<Fake> {
    let fake = Fake {
        plugins: Mutex::default(),
        icons: Mutex::default(),
        files: Mutex::new("files 1"),
        is_downloaded: AtomicBool::new(false),
        has_engine: AtomicBool::new(true),
        engine: Mutex::default(),
        asked: Mutex::default(),
        reads: Mutex::default(),
        codes: Mutex::default(),
        lists: Mutex::default(),
    };
    for (id, manifest) in plugins {
        fake.has(id, manifest);
    }
    Arc::new(fake)
}

/// A plugin that has marks. The person agreed to it, and the app asks it from now on.
pub(crate) fn fake_with_marks(cx: &mut App) -> Arc<Fake> {
    let allowed_plugins = BTreeMap::from([("marks".to_owned(), Agreed::default())]);
    let app = AppState {
        allowed_plugins,
        ..AppState::default()
    };
    persistence::init_with(cx, app);
    let plugins = fake(&[(
        "marks",
        r#"{"name": "Marks", "main": "main.js", "marks": [{"call": "marks"}]}"#,
    )]);
    plugins.install(cx);
    look_again(cx);
    plugins
}

impl Fake {
    /// The code marks the items of these names with these letters in the folder that it is asked about, and says this of
    /// them.
    pub(crate) fn marks_items(&self, items: &[(&str, &str, Option<&str>)]) {
        let Some(Asked::Marks(_, sends)) = self.next_list() else {
            panic!("a folder is asked about")
        };
        let mark = |(name, text, tip): &(&str, &str, Option<&str>)| {
            let (text, tip) = ((*text).to_owned(), tip.map(str::to_owned));
            let tone = Some(Tone::Good);
            ((*name).to_owned(), Mark { text, tone, tip })
        };
        let marks = items.iter().map(mark).collect();
        assert!(sends.try_send(Ok(Some(marks))).is_ok(), "it is waited for");
    }

    /// The plugin called `id` has this `manifest` from now on.
    pub(crate) fn has(&self, id: &str, manifest: &str) {
        let plugin = Plugin::read(id, manifest).unwrap_or_else(|fault| panic!("{id}: {fault:?}"));
        lock(&self.plugins).insert(id.to_owned(), plugin);
    }

    /// The plugin called `id` isn't there any more.
    pub(crate) fn loses(&self, id: &str) {
        lock(&self.plugins).remove(id);
    }

    /// Has the app ask these plugins.
    pub(crate) fn install(self: &Arc<Self>, cx: &mut App) {
        init_with(cx, self.clone());
    }

    /// So much of what runs the code has come.
    pub(crate) fn engine_comes(&self, done: u64) {
        let fetch = Fetch {
            stage: "Downloading".into(),
            done,
            total: ENGINE_SIZE,
        };
        let engine = lock(&self.engine);
        let engine = engine.as_ref().expect("it is on its way");
        assert!(engine.progress.try_send(fetch).is_ok(), "it is waited for");
    }

    /// What runs the code is here, or won't come. Whether anybody waited for it.
    pub(crate) fn engine_ends(&self, how: Result<(), CallError>) -> bool {
        self.has_engine.fetch_or(how.is_ok(), Ordering::Relaxed);
        let engine = lock(&self.engine).take();
        engine.is_some_and(|engine| engine.ends.try_send(how).is_ok())
    }

    /// What was asked to run since this was asked last.
    pub(crate) fn asked(&self) -> Vec<(String, Option<String>)> {
        std::mem::take(&mut lock(&self.asked))
    }

    /// The code that began to run last.
    pub(crate) fn code(&self) -> Arc<Code> {
        lock(&self.codes).last().expect("some code runs").clone()
    }

    /// The call without a page that waits longest for its answer.
    pub(crate) fn next_list(&self) -> Option<Asked> {
        lock(&self.lists).pop_front()
    }

    /// The `plugin`, when what was `agreed` to is enough for it, and there is what runs it if that `is_code`.
    ///
    /// # Errors
    ///
    /// What to ask otherwise.
    fn question_of(&self, plugin: Plugin, agreed: Option<Agreed>, is_code: bool) -> Result<Plugin, Box<Question>> {
        let files = plugin.starts_programs().then(|| (*lock(&self.files)).to_owned());
        let now = Agreed::to(&plugin.may, files);
        let needs_engine = is_code && plugin.native.is_none() && !self.has_engine.load(Ordering::Relaxed);
        if !needs_engine && agreed.as_ref().is_some_and(|agreed| agreed.covers(&now)) {
            return Ok(plugin);
        }
        Err(Box::new(Question {
            plugin,
            folder: FOLDER.into(),
            is_downloaded: self.is_downloaded.load(Ordering::Relaxed),
            now,
            before: agreed,
            needs_engine,
        }))
    }

    fn plugin(&self, id: &str) -> Plugin {
        lock(&self.plugins).get(id).expect("a plugin of this name").clone()
    }

    /// Lets `ask` wait for its answer.
    fn waits<T: Send + 'static>(&self, ask: impl FnOnce(Sends<T>) -> Asked) -> Fut<Result<T, Error>> {
        let (sends, answered) = async_channel::bounded(1);
        lock(&self.lists).push_back(ask(sends));
        Box::pin(async move { answered.recv().await.unwrap_or(Err(Error::NotRead)) })
    }
}

/// Code that has yet to do something.
fn begins(events: Channel<Event>, targets: Arc<[Target]>) -> Arc<Code> {
    Arc::new(Code {
        events,
        news: Mutex::default(),
        wishes: Mutex::default(),
        looks: Mutex::default(),
        shown: AtomicU64::new(0),
        pressed: Mutex::default(),
        dropped: Mutex::default(),
        acts: Mutex::default(),
        has_acted: AtomicBool::new(false),
        at_work: Mutex::default(),
        sights: Mutex::default(),
        is_over: AtomicBool::new(false),
        targets,
    })
}

impl Backend for Fake {
    fn usable(&self) -> Fut<Result<Usable, Error>> {
        let usable = Usable {
            plugins: lock(&self.plugins).values().cloned().collect(),
            has_engine: self.has_engine.load(Ordering::Relaxed),
        };
        Box::pin(async move { Ok(usable) })
    }

    fn fetch_engine(&self, progress: async_channel::Sender<Fetch>) -> Fut<Result<(), CallError>> {
        let (ends, ended) = async_channel::bounded(1);
        *lock(&self.engine) = Some(Fetching { progress, ends });
        Box::pin(async move { ended.recv().await.unwrap_or(Err(CallError::Cancelled)) })
    }

    fn stop_engine(&self) {
        self.engine_ends(Err(CallError::Cancelled));
    }

    fn around(&self, items: Arc<[Target]>, mut names: Vec<String>) -> Fut<HashSet<String>> {
        let paths = items.iter().map(|item| item.path.clone()).collect();
        names.sort();
        let (sends, answered) = async_channel::bounded(1);
        lock(&self.lists).push_back(Asked::Around(paths, names, sends));
        Box::pin(async move { answered.recv().await.unwrap_or_default() })
    }

    fn icon(&self, plugin: String) -> Fut<Option<Vec<u8>>> {
        Box::pin(ready(lock(&self.icons).get(&plugin).cloned()))
    }

    fn question(&self, plugin: String, agreed: Option<Agreed>) -> Fut<Result<Option<Box<Question>>, Error>> {
        let question = self.question_of(self.plugin(&plugin), agreed, true).err();
        Box::pin(async move { Ok(question) })
    }

    fn open(
        &self,
        plugin: String,
        (shows, label): (Shows, String),
        targets: Arc<[Target]>,
        agreed: Option<Agreed>,
        events: Channel<Event>,
    ) -> Fut<Result<Came, Error>> {
        let agreed_files = agreed.as_ref().and_then(|agreed| agreed.files.clone());
        lock(&self.asked).push((label.clone(), agreed_files));
        let Some(plugin) = lock(&self.plugins).get(&plugin).cloned() else {
            return Box::pin(async { Err(Error::Gone) });
        };
        let has_code = match shows {
            Shows::Command => plugin.command(&label).map(|command| command.call.is_some()),
            Shows::Preview => plugin
                .previews
                .iter()
                .any(|preview| preview.label == label)
                .then_some(true),
            Shows::Place => plugin.places.iter().any(|place| place.label == label).then_some(true),
        };
        let question = self.question_of(plugin, agreed, has_code == Some(true));
        let answer = match (has_code, question) {
            (None, _) => Err(Error::NoCommand),
            (Some(_), Err(question)) => Ok(Came::Ask(question)),
            (Some(false), Ok(_)) => Ok(Came::Started),
            (Some(true), Ok(plugin)) => {
                let code = begins(events, targets);
                lock(&self.codes).push(code.clone());
                Ok(Came::Runs {
                    plugin: Box::new(plugin),
                    session: Box::new(Running(code)),
                })
            }
        };
        let reads = lock(&self.reads).clone();
        Box::pin(async move {
            if let Some(reads) = reads {
                reads.recv().await.ok();
            }
            answer
        })
    }

    fn thumbnail(
        &self,
        _: String,
        path: PathBuf,
        side: u32,
        _: Option<Agreed>,
    ) -> Fut<Result<Option<Thumbnail>, Error>> {
        self.waits(|sends| Asked::Thumbnail(path, side, sends))
    }

    fn columns(
        &self,
        _: String,
        labels: Vec<String>,
        targets: Arc<[Target]>,
        _: Option<Agreed>,
    ) -> Fut<Result<Cells, Error>> {
        let paths = targets.iter().map(|target| target.path.clone()).collect();
        self.waits(|sends| Asked::Columns(labels, paths, sends))
    }

    fn marks(&self, _: String, folder: PathBuf, _: Option<Agreed>) -> Fut<Result<Marks, Error>> {
        self.waits(|sends| Asked::Marks(folder, sends))
    }

    fn search(
        &self,
        _: String,
        label: String,
        text: String,
        _: Option<Agreed>,
    ) -> Fut<Result<Option<Vec<Answer>>, Error>> {
        self.waits(|sends| Asked::Search(label, text, sends))
    }
}

/// What a search found: something of this name that the code of `fake` shows a page about.
pub(crate) fn leads_on(fake: &Arc<Fake>, title: &str) -> Answer {
    Answer {
        title: title.to_owned(),
        detail: None,
        leads_to: Leads::Function(Arc::new(Leading(fake.clone()))),
    }
}

/// A function that a search found something with.
struct Leading(Arc<Fake>);

impl fmt::Debug for Leading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Leading").finish_non_exhaustive()
    }
}

impl Opens for Leading {
    fn open(&self, events: Channel<Event>) -> Result<Box<dyn Session>, Error> {
        let code = begins(events, Arc::new([]));
        lock(&self.0.codes).push(code.clone());
        Ok(Box::new(Running(code)))
    }
}

impl Session for Running {
    fn news(&self) -> News {
        std::mem::take(&mut lock(&self.0.news))
    }

    fn wish(&self) -> Option<Wish> {
        lock(&self.0.wishes).pop_front()
    }

    fn look(&self) -> Option<AskedLook> {
        lock(&self.0.looks).pop_front()
    }

    fn stop(&self) {
        self.0.events.send(Event::Done).expect("Glint hears it");
    }

    fn has_acted(&self) -> bool {
        self.0.has_acted.load(Ordering::Relaxed)
    }

    fn at_work(&self) -> Option<&'static str> {
        *lock(&self.0.at_work)
    }

    fn comes_into_sight(&self, is_in_sight: bool) {
        lock(&self.0.sights).push(is_in_sight);
    }

    fn press(&self, press: Press) -> Fut<Result<(), Stopped>> {
        let (ends, ended) = async_channel::bounded(1);
        lock(&self.0.pressed).push(Pressed { press, ends });
        Box::pin(async move { ended.recv().await.unwrap_or(Err(Stopped::Ended)) })
    }

    fn drop_on(&self, press: Press, paths: Vec<PathBuf>) -> Fut<Result<(), Stopped>> {
        *lock(&self.0.dropped) = paths;
        self.press(press)
    }

    fn reaches(&self, path: &str) -> bool {
        !path.starts_with(NOBODYS)
    }

    /// A name without a dot is a folder's.
    fn item(&self, path: String, act: Act) -> Fut<Result<(PathBuf, bool), Stopped>> {
        lock(&self.0.acts).push((act, path.clone()));
        let found = if path == GONE {
            Err(Stopped::Said("It isn't there any more.".into()))
        } else {
            let is_folder = !path.contains('.');
            Ok((PathBuf::from(path), is_folder))
        };
        Box::pin(ready(found))
    }

    /// The pictures of these tests are in what the code says, and glint-core needs no file for one like that.
    fn draw(&self, picture: Picture, frame: Frame) -> Fut<Option<Drawn>> {
        let drawn = core_bridge::call(async move { Ok::<_, JoinError>(core::draw(picture, frame).await) });
        Box::pin(async move { drawn.await.ok().flatten() })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.is_over.store(true, Ordering::Relaxed);
    }
}

impl Code {
    /// It tells Glint something.
    pub(crate) fn says(&self, event: Event, cx: &mut VisualTestContext) {
        self.events.send(event).expect("Glint hears it");
        cx.run_until_parked();
    }

    /// It shows the page that `json` is.
    pub(crate) fn shows(&self, json: &str, cx: &mut VisualTestContext) {
        self.shows_with(json, &[], cx);
    }

    /// It shows the page that `json` is, whose pictures are in `bytes`.
    pub(crate) fn shows_with(&self, json: &str, bytes: &[u8], cx: &mut VisualTestContext) {
        lock(&self.news).page = Some(Page {
            version: self.shown.fetch_add(1, Ordering::Relaxed) + 1,
            ..page_of(json, bytes)
        });
        self.says(Event::News, cx);
        testing::frames(cx);
    }

    /// It shows its first page and has nothing more to do, and enough time has passed since.
    pub(crate) fn shows_first(&self, json: &str, cx: &mut VisualTestContext) {
        self.shows(json, cx);
        self.says(Event::Done, cx);
        cx.executor().advance_clock(super::settles::SETTLES);
    }

    pub(crate) fn is_at(&self, done: f64, of: f64, text: &str, cx: &mut VisualTestContext) {
        lock(&self.news).progress = Some(Progress {
            done,
            of: Some(of),
            text: Some(text.into()),
        });
        self.says(Event::News, cx);
    }

    /// The functions that were pressed.
    pub(crate) fn pressed(&self) -> Vec<String> {
        let pressed = lock(&self.pressed);
        pressed.iter().map(|pressed| pressed.press.press.clone()).collect()
    }

    /// What was pressed last.
    pub(crate) fn last(&self) -> Press {
        let pressed = lock(&self.pressed);
        pressed.last().expect("something was pressed").press.clone()
    }

    /// The files that were dropped on the page last.
    pub(crate) fn dropped(&self) -> Vec<PathBuf> {
        lock(&self.dropped).clone()
    }

    /// The items on its pages that the person had something done with.
    pub(crate) fn acts(&self) -> Vec<(Act, String)> {
        lock(&self.acts).clone()
    }

    /// Whether anyone waits for what was pressed last.
    pub(crate) fn is_waited_for(&self) -> bool {
        lock(&self.pressed).last().is_some_and(|last| !last.ends.is_closed())
    }

    /// The function that was pressed last ends.
    pub(crate) fn ends(&self, how: Result<(), Stopped>, cx: &mut VisualTestContext) {
        let ends = lock(&self.pressed).last().expect("something was pressed").ends.clone();
        ends.try_send(how).expect("it is waited for");
        cx.run_until_parked();
    }

    pub(crate) fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Relaxed)
    }
}
