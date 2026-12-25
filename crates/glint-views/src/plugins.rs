//! What plugins add to Glint's windows: which of them there are (`Known`), and the pages that their code shows (`page`).
//!
//! [`Backend`] has the calls into glint-core that start a plugin's code, and a [`Session`] is what goes on between the code
//! and a page. `dialogs::plugin` has the dialogs that the pages of commands come up in, with the question before a plugin
//! runs at all.

use crate::components::file_grid::thumbnail;
use crate::components::settings::{self, Fetch};
use crate::core_bridge::CallError;
use crate::kit::prelude::*;
use crate::{core_bridge, persistence};
use glint_core::host::async_runtime::{self, JoinError};
use glint_core::host::ipc::Channel;
use glint_core::plugins::{
    self, Act, AskedLook, Drawn, Error, Event, Frame, Function, News, Outcome, Question, Shows, Stopped, Usable, Wish,
};
use glint_core::thumbs::Thumbnail;
use glint_core::tools::ENGINE;
use glint_model::custom::Target;
use glint_model::plugins::value::Value;
use glint_model::plugins::wire::Press;
use glint_model::plugins::{Agreed, Mark, Plugin, picture};
use icons::Icons;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

pub(crate) mod columns;
pub(crate) mod draw;
pub(crate) mod engine;
#[cfg(test)]
pub(crate) mod fake;
pub(crate) mod icons;
mod known;
pub mod making;
pub(crate) mod marks;
#[cfg(any(test, feature = "test-support"))]
pub(crate) mod none;
pub(crate) mod page;
pub(crate) mod settles;
pub(crate) mod showing;
mod svg;

pub(crate) use columns::{Columns, Stands};
pub(crate) use engine::Engine;
pub(crate) use icons::{OwnIcon, own_icon};
pub(crate) use known::Known;
pub(crate) use marks::{PluginMarks, Signs};
pub(crate) use svg::reads_svgs;

/// What glint-core answers later.
pub type Fut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What a plugin's columns have for each item it was asked about, or nothing when the person would have to be asked first.
pub type Cells = Option<Vec<Vec<Value>>>;

/// What a plugin says of the items in a folder, by their names in lower case. Nothing as for [`Cells`].
pub type Marks = Option<HashMap<String, Mark>>;

/// The calls into glint-core. The app uses [`CoreBackend`]; tests a fake. Those that answer with a list end once nobody
/// waits for that any more.
pub trait Backend: Send + Sync {
    /// `glint_core::plugins::usable`.
    fn usable(&self) -> Fut<Result<Usable, Error>>;

    /// Downloads what runs the code of plugins, `glint_core::tools::ENGINE`. `progress` hears how far that is.
    fn fetch_engine(&self, progress: async_channel::Sender<Fetch>) -> Fut<Result<(), CallError>>;

    /// Stops that.
    fn stop_engine(&self);

    /// `glint_core::plugins::around`.
    fn around(&self, items: Arc<[Target]>, names: Vec<String>) -> Fut<HashSet<String>>;

    /// `glint_core::plugins::icon`.
    fn icon(&self, plugin: String) -> Fut<Option<Vec<u8>>>;

    /// `glint_core::plugins::question`.
    fn question(&self, plugin: String, agreed: Option<Agreed>) -> Fut<Result<Option<Box<Question>>, Error>>;

    /// `glint_core::plugins::open`.
    fn open(
        &self,
        plugin: String,
        shows: (Shows, String),
        targets: Arc<[Target]>,
        agreed: Option<Agreed>,
        events: Channel<Event>,
    ) -> Fut<Result<Came, Error>>;

    /// `glint_core::plugins::thumbnail`. The plugin stops drawing once nobody waits for it.
    fn thumbnail(
        &self,
        plugin: String,
        path: PathBuf,
        side: u32,
        agreed: Option<Agreed>,
    ) -> Fut<Result<Option<Thumbnail>, Error>>;

    /// `glint_core::plugins::columns`.
    fn columns(
        &self,
        plugin: String,
        labels: Vec<String>,
        targets: Arc<[Target]>,
        agreed: Option<Agreed>,
    ) -> Fut<Result<Cells, Error>>;

    /// `glint_core::plugins::marks`.
    fn marks(&self, plugin: String, folder: PathBuf, agreed: Option<Agreed>) -> Fut<Result<Marks, Error>>;

    /// `glint_core::plugins::search`.
    fn search(
        &self,
        plugin: String,
        label: String,
        text: String,
        agreed: Option<Agreed>,
    ) -> Fut<Result<Option<Vec<Answer>>, Error>>;
}

/// What a plugin found for a text in the palette: `glint_core::plugins::Answer`.
pub struct Answer {
    /// What it is called.
    pub title: String,
    /// What there is to say of it.
    pub detail: Option<String>,
    /// What comes of choosing it.
    pub leads_to: Leads,
}

/// What comes of choosing an [`Answer`]: `glint_core::plugins::Leads`.
#[derive(Clone)]
pub enum Leads {
    /// An item opens.
    Item { path: PathBuf, is_folder: bool },
    /// The plugin's code does something.
    Function(Arc<dyn Opens>),
}

/// A function of a plugin's code that it found something with: `glint_core::plugins::Function`.
pub trait Opens: fmt::Debug + Send + Sync {
    /// Has the code do it. What comes of it goes to `events`.
    ///
    /// # Errors
    ///
    /// When the process with the code has ended.
    fn open(&self, events: Channel<Event>) -> Result<Box<dyn Session>, Error>;
}

/// What came of choosing something of a plugin: `glint_core::plugins::Outcome`.
pub enum Came {
    /// Its program was started.
    Started,
    /// The code of `plugin` does it, for as long as the `session` is there.
    Runs {
        plugin: Box<Plugin>,
        session: Box<dyn Session>,
    },
    /// Nothing runs: the person has to be asked first.
    Ask(Box<Question>),
}

/// Something that a plugin's code does for a page: `glint_core::plugins::Session`.
pub trait Session: Send {
    /// What is new since this was asked last.
    fn news(&self) -> News;

    /// The next thing that the code asks the person for.
    fn wish(&self) -> Option<Wish>;

    /// The next thing that it asks about the look of the window.
    fn look(&self) -> Option<AskedLook>;

    /// Stops the function that it all began with, where that goes on once it has shown the page. The page stays.
    fn stop(&self);

    /// Whether the plugin's code has done something that would be done twice if it all began again.
    fn has_acted(&self) -> bool;

    /// What the person's agent is called that is at work for the page, if one is.
    fn at_work(&self) -> Option<&'static str>;

    /// Tells the code whether the page `is_in_sight`, which it is as long as nothing else is said.
    fn comes_into_sight(&self, is_in_sight: bool);

    /// Has the page's function run that `press` names. It is stopped once nobody waits for the answer.
    fn press(&self, press: Press) -> Fut<Result<(), Stopped>>;

    /// The same with the items at `paths`, which were dropped on the page.
    fn drop_on(&self, press: Press, paths: Vec<PathBuf>) -> Fut<Result<(), Stopped>>;

    /// Whether the code has a right to what is at `path`, which it says is on the page.
    fn reaches(&self, path: &str) -> bool;

    /// Finds the item at `path` on the page, for this to be done with it: the path that it has, and whether it is a folder.
    fn item(&self, path: String, act: Act) -> Fut<Result<(PathBuf, bool), Stopped>>;

    /// A `picture` of the page as it is seen in its `frame`. `None` when it can't be made.
    fn draw(&self, picture: picture::Picture, frame: Frame) -> Fut<Option<Drawn>>;
}

/// glint-core.
pub struct CoreBackend {
    /// What installs tools, of which one runs the code of plugins. Nothing does where Glint itself doesn't run.
    tools: Option<settings::CoreBackend>,
}

impl CoreBackend {
    fn new(cx: &App) -> Self {
        let core = cx.try_global::<core_bridge::Core>();
        Self {
            tools: core.map(|core| settings::CoreBackend::new(core.app.clone())),
        }
    }
}

impl Backend for CoreBackend {
    fn usable(&self) -> Fut<Result<Usable, Error>> {
        core_bridge::call(plugins::usable())
    }

    fn fetch_engine(&self, progress: async_channel::Sender<Fetch>) -> Fut<Result<(), CallError>> {
        match &self.tools {
            Some(tools) => settings::Backend::tool_install(tools, ENGINE.id.to_owned(), progress),
            None => Box::pin(async { Err(CallError::Cancelled) }),
        }
    }

    fn stop_engine(&self) {
        if let Some(tools) = &self.tools {
            settings::Backend::cancel_install(tools, ENGINE.id.to_owned());
        }
    }

    fn around(&self, items: Arc<[Target]>, names: Vec<String>) -> Fut<HashSet<String>> {
        let looks = async_runtime::spawn(plugins::around(items, names));
        Box::pin(async move { looks.await.unwrap_or_default() })
    }

    fn icon(&self, plugin: String) -> Fut<Option<Vec<u8>>> {
        if_any(plugins::icon(plugin))
    }

    fn question(&self, plugin: String, agreed: Option<Agreed>) -> Fut<Result<Option<Box<Question>>, Error>> {
        core_bridge::call(plugins::question(plugin, agreed))
    }

    fn open(
        &self,
        plugin: String,
        shows: (Shows, String),
        targets: Arc<[Target]>,
        agreed: Option<Agreed>,
        events: Channel<Event>,
    ) -> Fut<Result<Came, Error>> {
        let opened = core_bridge::call(plugins::open(plugin, shows, targets, agreed, events));
        Box::pin(async move {
            Ok(match opened.await? {
                Outcome::Started => Came::Started,
                Outcome::Runs { plugin, session } => Came::Runs {
                    plugin,
                    session: Box::new(session),
                },
                Outcome::Ask(question) => Came::Ask(question),
            })
        })
    }

    fn thumbnail(
        &self,
        plugin: String,
        path: PathBuf,
        side: u32,
        agreed: Option<Agreed>,
    ) -> Fut<Result<Option<Thumbnail>, Error>> {
        core_bridge::call_while_wanted(plugins::thumbnail(plugin, path, side, agreed))
    }

    fn columns(
        &self,
        plugin: String,
        labels: Vec<String>,
        targets: Arc<[Target]>,
        agreed: Option<Agreed>,
    ) -> Fut<Result<Cells, Error>> {
        core_bridge::call_while_wanted(plugins::columns(plugin, labels, targets, agreed))
    }

    fn marks(&self, plugin: String, folder: PathBuf, agreed: Option<Agreed>) -> Fut<Result<Marks, Error>> {
        core_bridge::call_while_wanted(plugins::marks(plugin, folder, agreed))
    }

    fn search(
        &self,
        plugin: String,
        label: String,
        text: String,
        agreed: Option<Agreed>,
    ) -> Fut<Result<Option<Vec<Answer>>, Error>> {
        let searching = core_bridge::call_while_wanted(plugins::search(plugin, label, text, agreed));
        let answer = |found: plugins::Answer| Answer {
            title: found.title,
            detail: found.detail,
            leads_to: match found.leads_to {
                plugins::Leads::Item { path, is_folder } => Leads::Item { path, is_folder },
                plugins::Leads::Function(function) => Leads::Function(Arc::new(function)),
            },
        };
        Box::pin(async move { Ok(searching.await?.map(|found| found.into_iter().map(answer).collect())) })
    }
}

/// The answer of a call into glint-core that has one or not. It has none either when that panicked.
pub(crate) fn if_any<T: Send + 'static>(call: impl Future<Output = Option<T>> + Send + 'static) -> Fut<Option<T>> {
    let answer = core_bridge::call(async move { Ok::<_, JoinError>(call.await) });
    Box::pin(async move { answer.await.ok().flatten() })
}

impl Opens for Function {
    fn open(&self, events: Channel<Event>) -> Result<Box<dyn Session>, Error> {
        Ok(Box::new(self.open(events)?))
    }
}

impl Session for plugins::Session {
    fn news(&self) -> News {
        self.news()
    }

    fn wish(&self) -> Option<Wish> {
        self.wish()
    }

    fn look(&self) -> Option<AskedLook> {
        self.look()
    }

    fn stop(&self) {
        self.stop();
    }

    fn has_acted(&self) -> bool {
        self.has_acted()
    }

    fn at_work(&self) -> Option<&'static str> {
        self.at_work()
    }

    fn comes_into_sight(&self, is_in_sight: bool) {
        self.comes_into_sight(is_in_sight);
    }

    fn press(&self, press: Press) -> Fut<Result<(), Stopped>> {
        Box::pin(self.press(press))
    }

    fn drop_on(&self, press: Press, paths: Vec<PathBuf>) -> Fut<Result<(), Stopped>> {
        Box::pin(self.drop_on(press, paths))
    }

    fn reaches(&self, path: &str) -> bool {
        self.reaches(path)
    }

    fn item(&self, path: String, act: Act) -> Fut<Result<(PathBuf, bool), Stopped>> {
        Box::pin(self.item(path, act))
    }

    fn draw(&self, picture: picture::Picture, frame: Frame) -> Fut<Option<Drawn>> {
        Box::pin(self.draw(picture, frame))
    }
}

struct Shared {
    backend: Arc<dyn Backend>,
    icons: Entity<Icons>,
    known: Option<Entity<Known>>,
    engine: Option<Entity<Engine>>,
    columns: Option<Entity<Columns>>,
    marks: Option<Entity<PluginMarks>>,
}

impl Global for Shared {}

/// Has plugins run through `backend` (tests pass a fake), and not glint-core. Whoever knew the plugins there were before
/// hears of those that it has.
pub fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    if !cx.has_global::<Shared>() {
        let icons = cx.new(|_| Icons::default());
        cx.set_global(Shared {
            backend,
            icons,
            known: None,
            engine: None,
            columns: None,
            marks: None,
        });
        return;
    }
    let shared = cx.global_mut::<Shared>();
    shared.backend = backend;
    if shared.known.is_some() {
        look_again(cx);
    }
}

/// Who runs plugins.
pub(crate) fn backend(cx: &mut App) -> Arc<dyn Backend> {
    if !cx.has_global::<Shared>() {
        reads_svgs(cx);
        let core = CoreBackend::new(cx);
        init_with(cx, Arc::new(core));
    }
    cx.global::<Shared>().backend.clone()
}

/// Which of the names that commands of `plugins` are only for lie around all of the `items` (`PluginCommand::within`).
/// `None` when there is no such command.
pub(crate) fn look_around(
    plugins: &[Plugin],
    items: impl FnOnce() -> Arc<[Target]>,
    cx: &mut App,
) -> Option<Fut<HashSet<String>>> {
    let commands = plugins.iter().flat_map(|plugin| &plugin.commands);
    let names: HashSet<&String> = commands.flat_map(|command| &command.within).collect();
    if names.is_empty() {
        return None;
    }
    let names = names.into_iter().cloned().collect();
    Some(backend(cx).around(items(), names))
}

/// What the person agreed to with the plugin in the folder of this name, if they did.
pub(crate) fn agreed_to(plugin: &str, cx: &App) -> Option<Agreed> {
    persistence::app(cx)?.allowed_plugins.get(plugin).cloned()
}

/// The icons of the plugins on this PC.
fn icons(cx: &mut App) -> Entity<Icons> {
    backend(cx);
    cx.global::<Shared>().icons.clone()
}

/// The plugins that can be used. The first who asks has them read.
pub(crate) fn known(cx: &mut App) -> Entity<Known> {
    backend(cx);
    if let Some(known) = &cx.global::<Shared>().known {
        return known.clone();
    }
    let known = cx.new(Known::new);
    cx.global_mut::<Shared>().known = Some(known.clone());
    known
}

/// What runs the code of plugins, and comes once somebody asks for it.
pub(crate) fn engine(cx: &mut App) -> Entity<Engine> {
    backend(cx);
    if let Some(engine) = &cx.global::<Shared>().engine {
        return engine.clone();
    }
    let engine = cx.new(|_| Engine::default());
    cx.global_mut::<Shared>().engine = Some(engine.clone());
    engine
}

/// Whether somebody has to agree to the download of what runs the code of `plugin`: it isn't here, nor on its way.
pub(crate) fn needs_engine(plugin: &Plugin, cx: &App) -> bool {
    let Some(shared) = cx.try_global::<Shared>() else {
        return false;
    };
    let known = shared.known.as_ref();
    let comes = shared.engine.as_ref().is_some_and(|engine| engine.read(cx).comes());
    !comes && known.is_some_and(|known| known.read(cx).needs_engine(plugin))
}

/// What the plugins' columns have for the items in the lists.
pub(crate) fn columns(cx: &mut App) -> Entity<Columns> {
    let known = known(cx);
    if let Some(columns) = &cx.global::<Shared>().columns {
        return columns.clone();
    }
    let columns = cx.new(|cx| Columns::new(known, cx));
    cx.global_mut::<Shared>().columns = Some(columns.clone());
    columns
}

/// What plugins say of the items in the folders in sight.
pub(crate) fn marks(cx: &mut App) -> Entity<PluginMarks> {
    let known = known(cx);
    if let Some(marks) = &cx.global::<Shared>().marks {
        return marks.clone();
    }
    let marks = cx.new(|cx| PluginMarks::new(known, cx));
    cx.global_mut::<Shared>().marks = Some(marks.clone());
    marks
}

/// Reads again which plugins there are, and the icon of each as it is drawn.
pub(crate) fn look_again(cx: &mut App) {
    known(cx).update(cx, Known::look_again);
    icons(cx).update(cx, |icons, _| icons.look_again());
}

/// The person wants to see all anew (F5).
pub(crate) fn refresh(cx: &mut App) {
    thumbnail::refresh(cx);
    come_back(cx);
}

/// The person comes back to the window. They may have put a plugin in its folder or changed one, and what plugins have said
/// of files may be too old.
pub fn come_back(cx: &mut App) {
    look_again(cx);
    thumbnail::come_back(cx);
    let shared = cx.global::<Shared>();
    let (columns, marks) = (shared.columns.clone(), shared.marks.clone());
    if let Some(columns) = columns {
        columns.update(cx, |columns, cx| columns.renew(|_| true, cx));
    }
    if let Some(marks) = marks {
        marks.update(cx, |marks, cx| marks.renew(|_| true, cx));
    }
}

/// The code of the plugin `id` has done something for the person. What it says of files may be something else now.
pub(crate) fn has_run(id: &str, cx: &mut App) {
    let Some(shared) = cx.try_global::<Shared>() else {
        return;
    };
    let (columns, marks) = (shared.columns.clone(), shared.marks.clone());
    if let Some(columns) = columns {
        columns.update(cx, |columns, cx| columns.has_run(id, cx));
    }
    if let Some(marks) = marks {
        marks.update(cx, |marks, cx| marks.renew(|plugin| plugin == id, cx));
    }
}
