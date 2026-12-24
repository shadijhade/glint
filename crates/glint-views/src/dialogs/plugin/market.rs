//! The marketplace of plugins (`glint_core::plugins::market`): a list to look through, a page about each plugin, and
//! installing, updating and removing them. Everything that is installed is here, from wherever it came.
//!
//! `Market` has what is listed and installed, and what is under way: an install goes on when the dialog closes.
//! `MarketView` is the dialog, and `ask` the question before a plugin may do something it wasn't agreed to yet.

use crate::kit::prelude::*;
use crate::platform::secondary;
use crate::plugins::{Fut, reads_svgs};
use crate::{core_bridge, dialogs, theme};
use glint_core::host::async_runtime::JoinError;
use glint_core::host::ipc::Channel;
use glint_core::plugins::market::{self, Error, List, Over};
use glint_core::plugins::{self, Drawn, Found, Frame, Given, Kind};
use glint_model::plugins::Agreed;
use glint_model::plugins::market::{Hosted, Release};
use glint_model::plugins::picture::Picture as Recipe;
use model::Market;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use view::MarketView;

mod about;
mod ask;
mod icons;
mod large;
mod make;
mod model;
#[cfg(any(test, feature = "test-support"))]
pub mod offline;
mod rows;
mod submit;
mod view;
mod workshop;

#[cfg(test)]
mod tests;

pub use model::Tell;
pub use view::Place;

/// How another window asks the main one for the marketplace, where it asks for a section of Settings.
pub const SECTION: &str = "plugin-market";

/// How it asks for a new plugin there.
pub const MAKE_SECTION: &str = "plugin-make";

/// The calls into glint-core. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// `glint_core::plugins::market::kept`.
    fn kept(&self) -> Fut<Option<List>>;

    /// `glint_core::plugins::market::fetch`.
    fn fetch(&self) -> Fut<Result<List, Error>>;

    /// `glint_core::plugins::market::file`.
    fn file(&self, hosted: Hosted) -> Fut<Result<Vec<u8>, Error>>;

    /// `glint_core::plugins::market::install`.
    fn install(
        &self,
        release: Release,
        over: Over,
        stop: Arc<AtomicBool>,
        progress: Channel<u64>,
    ) -> Fut<Result<Agreed, Error>>;

    /// `glint_core::plugins::market::remove`.
    fn remove(&self, id: String) -> Fut<Result<(), Error>>;

    /// `glint_core::plugins::list`.
    fn installed(&self) -> Fut<Result<Vec<Found>, plugins::Error>>;

    /// `glint_core::plugins::switch`.
    fn switch(&self, id: String, on: bool) -> Fut<Result<(), plugins::Error>>;

    /// `glint_core::plugins::given`.
    fn given(&self, id: String) -> Fut<Result<Given, plugins::Error>>;

    /// `glint_core::plugins::take_back`.
    fn take_back(&self, id: String, kind: Kind, one: String) -> Fut<Result<(), plugins::Error>>;

    /// `glint_core::plugins::icon`.
    fn icon(&self, id: String) -> Fut<Option<Vec<u8>>>;

    /// `glint_core::plugins::page`.
    fn page(&self, id: String) -> Fut<Option<String>>;

    /// `glint_core::plugins::made_folder`.
    fn folder(&self) -> Fut<Result<PathBuf, plugins::Error>>;

    /// `glint_core::plugins::draw`.
    fn draw(&self, picture: Recipe, frame: Frame) -> Fut<Option<Drawn>>;
}

/// glint-core.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn kept(&self) -> Fut<Option<List>> {
        if_any(market::kept())
    }

    fn fetch(&self) -> Fut<Result<List, Error>> {
        core_bridge::call(market::fetch())
    }

    fn file(&self, hosted: Hosted) -> Fut<Result<Vec<u8>, Error>> {
        core_bridge::call(market::file(hosted))
    }

    fn install(
        &self,
        release: Release,
        over: Over,
        stop: Arc<AtomicBool>,
        progress: Channel<u64>,
    ) -> Fut<Result<Agreed, Error>> {
        core_bridge::call(market::install(release, over, stop, progress))
    }

    fn remove(&self, id: String) -> Fut<Result<(), Error>> {
        core_bridge::call(market::remove(id))
    }

    fn installed(&self) -> Fut<Result<Vec<Found>, plugins::Error>> {
        core_bridge::call(plugins::list())
    }

    fn switch(&self, id: String, on: bool) -> Fut<Result<(), plugins::Error>> {
        core_bridge::call(plugins::switch(id, on))
    }

    fn given(&self, id: String) -> Fut<Result<Given, plugins::Error>> {
        core_bridge::call(plugins::given(id))
    }

    fn take_back(&self, id: String, kind: Kind, one: String) -> Fut<Result<(), plugins::Error>> {
        core_bridge::call(plugins::take_back(id, kind, one))
    }

    fn icon(&self, id: String) -> Fut<Option<Vec<u8>>> {
        if_any(plugins::icon(id))
    }

    fn page(&self, id: String) -> Fut<Option<String>> {
        if_any(plugins::page(id))
    }

    fn folder(&self) -> Fut<Result<PathBuf, plugins::Error>> {
        core_bridge::call(plugins::made_folder())
    }

    fn draw(&self, picture: Recipe, frame: Frame) -> Fut<Option<Drawn>> {
        if_any(plugins::draw(picture, frame))
    }
}

/// The answer of a core call that has one or not. It has none either when the call panicked.
fn if_any<T: Send + 'static>(call: impl Future<Output = Option<T>> + Send + 'static) -> Fut<Option<T>> {
    let answer = core_bridge::call(async move { Ok::<_, JoinError>(call.await) });
    Box::pin(async move { answer.await.ok().flatten() })
}

/// The marketplace of this app, made when it is asked for first.
struct Shared(Entity<Market>);

impl Global for Shared {}

/// The dialog, while it is open.
struct Open(WeakEntity<MarketView>);

impl Global for Open {}

/// Has the marketplace go through `backend` (tests pass a fake), and not glint-core.
pub fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    let market = cx.new(|_| Market::new(backend));
    cx.set_global(Shared(market));
}

/// Looks at the marketplace once a day, as long as a plugin from there is installed. `tell` says what it took back.
pub fn watch(tell: Tell, cx: &mut App) {
    shared(cx).update(cx, |market, cx| market.watch(tell, cx));
}

/// How many plugins on this PC there is a later release of, as far as is known by now.
#[must_use]
pub fn updates(cx: &App) -> usize {
    let market = cx.try_global::<Shared>();
    market.map_or(0, |market| market.0.read(cx).updates().count())
}

/// Whether the page about the plugin called `id` on this PC is open.
pub(crate) fn is_about(id: &str, cx: &App) -> bool {
    let view = cx.try_global::<Open>().and_then(|open| open.0.upgrade());
    view.is_some_and(|view| view.read(cx).is_about(id, cx))
}

/// The marketplace of this app.
fn shared(cx: &mut App) -> Entity<Market> {
    if !cx.has_global::<Shared>() {
        reads_svgs(cx);
        init_with(cx, Arc::new(CoreBackend));
    }
    cx.global::<Shared>().0.clone()
}

/// Asks what a new plugin is to be, and makes it. The main window keeps what is known of plugins, so another window has
/// that one ask.
pub fn make_one(window: &mut Window, cx: &mut App) {
    if secondary::is_secondary() {
        secondary::open_main_settings(window, cx, Some(MAKE_SECTION));
        return;
    }
    let market = shared(cx);
    market.update(cx, Market::look);
    make::ask(market, window, cx);
}

/// Opens the page about the plugin called `id` on this PC, from where whoever makes it goes on.
fn show_made(id: String, window: &mut Window, cx: &mut App) {
    open(Place::Installed, window, cx);
    if let Some(view) = cx.try_global::<Open>().and_then(|open| open.0.upgrade()) {
        view.update(cx, |view, cx| view.wait_for(id, cx));
    }
}

/// Opens the marketplace at the page about the plugin that it offers as `id`, for whoever wants what that adds.
pub fn show(id: &str, window: &mut Window, cx: &mut App) {
    open(Place::Browse, window, cx);
    if let Some(view) = cx.try_global::<Open>().and_then(|open| open.0.upgrade()) {
        view.update(cx, |view, cx| view.show(id.to_owned(), window, cx));
    }
}

/// Opens the marketplace at `place`, or goes there when it is open. What it changes is the main window's to keep, so
/// another window has that one open it.
pub fn open(place: Place, window: &mut Window, cx: &mut App) {
    if secondary::is_secondary() {
        secondary::open_main_settings(window, cx, Some(SECTION));
        return;
    }
    let is_open = window.has_active_dialog(cx);
    let open = cx.try_global::<Open>().and_then(|open| open.0.upgrade());
    if let Some(view) = open.filter(|_| is_open) {
        view.update(cx, |view, cx| view.go_to(place, window, cx));
        return;
    }
    let market = shared(cx);
    market.update(cx, Market::look);
    let view = cx.new(|cx| MarketView::new(market, place, window, cx));
    cx.set_global(Open(view.downgrade()));
    let width = (window.viewport_size().width * 0.92).min(theme::rem_size(cx) * 62.);
    dialogs::show_whole(window, cx, width, view.clone());
    window.defer(cx, move |window, cx| {
        view.update(cx, |view, cx| view.begins(window, cx));
    });
}
