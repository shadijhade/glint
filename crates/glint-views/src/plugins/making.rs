//! The plugins that the person makes on this PC. Glint watches their folders: what they have in the window begins again
//! once a file of theirs is saved (`Changed`), their code is looked at, and what is wrong in it is said with the way
//! there.

use super::{Engine, Fut, Known, agreed_to, engine, has_run, known, look_again};
use crate::components::file_grid::thumbnail;
use crate::components::settings::widgets::bad;
use crate::dialogs::plugin::faults::words;
use crate::dialogs::plugin::market;
use crate::kit::prelude::*;
use crate::{core_bridge, persistence, state, t};
use glint_core::host::async_runtime::JoinError;
use glint_core::host::ipc::Channel;
use glint_core::plugins::{self, Error, Found, New, NotRead, Stopped};
use glint_model::format::plural_sentence;
use glint_model::plugins::check::{Looked, Step, Wrong};
use glint_model::plugins::wire::Spot;
use glint_model::plugins::{Agreed, MANIFEST};
use std::any::Any;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod tests;

/// What is looked at after each change. It takes half a second, and says nothing of what only the marketplace asks for.
const AT_ONCE: &[Step] = &[Step::Code, Step::Types];

/// The calls into glint-core for who makes a plugin. The app uses [`CoreBackend`]; tests a fake.
pub(crate) trait Backend: Send + Sync {
    /// `glint_core::plugins::make`.
    fn make(&self, new: New) -> Fut<Result<PathBuf, Error>>;

    /// `glint_core::plugins::renew`.
    fn renew(&self, id: String) -> Fut<Result<(), Error>>;

    /// `glint_core::plugins::watch`: it goes on for as long as the answer is held.
    fn watch(&self, ids: Vec<String>, changed: Channel<String>) -> Fut<Result<Box<dyn Any + Send>, Error>>;

    /// The one of `glint_core::plugins::list` that is called `id`, if it is still there.
    fn found(&self, id: String) -> Fut<Option<Found>>;

    /// `glint_core::plugins::check`. It ends once nobody waits for it.
    fn check(&self, id: String, steps: &'static [Step], made: Channel<Looked>) -> Fut<Result<(), Error>>;

    /// `glint_core::plugins::edit`.
    fn edit(&self, id: String, spot: Option<Spot>, editor: Option<PathBuf>) -> Fut<Result<(), Error>>;

    /// `glint_core::plugins::pack`.
    fn pack(&self, id: String) -> Fut<Result<PathBuf, Error>>;

    /// `glint_core::plugins::log`.
    fn log(&self, id: &str) -> Vec<String>;
}

/// glint-core.
pub(crate) struct CoreBackend;

impl Backend for CoreBackend {
    fn make(&self, new: New) -> Fut<Result<PathBuf, Error>> {
        core_bridge::call(plugins::make(new))
    }

    fn renew(&self, id: String) -> Fut<Result<(), Error>> {
        core_bridge::call(plugins::renew(id))
    }

    fn watch(&self, ids: Vec<String>, changed: Channel<String>) -> Fut<Result<Box<dyn Any + Send>, Error>> {
        let watching = core_bridge::call(plugins::watch(ids, changed));
        Box::pin(async move { Ok(Box::new(watching.await?) as Box<dyn Any + Send>) })
    }

    fn found(&self, id: String) -> Fut<Option<Found>> {
        let list = core_bridge::call(async { Ok::<_, JoinError>(plugins::list().await) });
        Box::pin(async move { list.await.ok()?.ok()?.into_iter().find(|found| found.id == id) })
    }

    fn check(&self, id: String, steps: &'static [Step], made: Channel<Looked>) -> Fut<Result<(), Error>> {
        core_bridge::call_while_wanted(plugins::check(id, steps, made))
    }

    fn edit(&self, id: String, spot: Option<Spot>, editor: Option<PathBuf>) -> Fut<Result<(), Error>> {
        core_bridge::call(plugins::edit(id, spot, editor))
    }

    fn pack(&self, id: String) -> Fut<Result<PathBuf, Error>> {
        core_bridge::call(plugins::pack(id))
    }

    fn log(&self, id: &str) -> Vec<String> {
        plugins::log(id)
    }
}

/// Somebody has changed the plugin called so.
pub(crate) struct Changed(pub(crate) String);

impl EventEmitter<Changed> for Making {}

/// Finds the window that something is said in, if there is one now.
pub type WindowOf = fn(&App) -> Option<AnyWindowHandle>;

/// The plugins that the person makes.
pub(crate) struct Making {
    backend: Arc<dyn Backend>,
    known: Entity<Known>,
    /// Where what is wrong with one is said, while the person doesn't look at it anyway.
    window: Option<WindowOf>,
    /// By id.
    each: BTreeMap<String, Made>,
    /// Hears what changes in their folders.
    watching: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

/// What is known of a plugin that the person makes.
#[derive(Default)]
pub(crate) struct Made {
    /// What is wrong with it, by the last look at it.
    wrong: Vec<Wrong>,
    /// Why nobody could look at it.
    trouble: Option<SharedString>,
    /// What went wrong when its code ran for something that has no page to say it on, since it was changed last.
    fault: Option<Fault>,
    /// Whether it was looked at.
    was_seen: bool,
    /// Looks at it.
    looks: Option<Task<()>>,
}

/// Why something of a plugin's came to nothing, and where in its code that is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fault {
    pub(crate) why: SharedString,
    spot: Option<Spot>,
}

/// What the notices about one plugin have in common: a later one takes the place of the one before.
struct IsWrong;

struct Shared(Entity<Making>);

impl Global for Shared {}

/// Has the plugins that the person makes go through `backend` (tests pass a fake), and not glint-core.
pub(crate) fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    let (known, engine) = (known(cx), engine(cx));
    let making = cx.new(|cx| Making::new(backend, known, &engine, cx));
    cx.set_global(Shared(making));
}

/// The plugins that the person makes.
pub(crate) fn making(cx: &mut App) -> Entity<Making> {
    if !cx.has_global::<Shared>() {
        init_with(cx, Arc::new(CoreBackend));
    }
    cx.global::<Shared>().0.clone()
}

/// Watches the plugins that the person makes. What is wrong with one is said in this `window`.
pub fn follow(window: WindowOf, cx: &mut App) {
    making(cx).update(cx, |making, _| making.window = Some(window));
}

/// Whether the person makes the plugin called `id`.
pub(crate) fn is_made(id: &str, cx: &App) -> bool {
    agreed_to(id, cx).is_some_and(|agreed| agreed.in_making)
}

/// The person makes the plugin called `id` from now on, or no more.
pub(crate) fn set_made(id: &str, is_made: bool, cx: &mut App) {
    persistence::update_app(cx, |app| {
        app.allowed_plugins.entry(id.to_owned()).or_default().in_making = is_made;
    });
    making(cx);
    look_again(cx);
}

/// The code of the plugin called `id` had this `error` where there is no page to say it on.
pub(crate) fn has_failed(id: &str, error: &Error, cx: &mut App) {
    if let Error::Stopped(stopped) = error
        && is_made(id, cx)
    {
        let fault = Fault::from(stopped);
        making(cx).update(cx, |making, cx| making.has_failed(id, fault, cx));
    }
}

/// Opens the code of the plugin called `id`, at `spot` if there is one.
pub(crate) fn edit(id: &str, spot: Option<Spot>, window: &mut Window, cx: &mut App) {
    let editor = state::editor(cx);
    let editing = making(cx).read(cx).backend.edit(id.to_owned(), spot, editor);
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = editing.await {
                cx.update(|window, cx| bad(window, cx, t!("Couldn't open the code"), error.to_string()))
                    .ok();
            }
        })
        .detach();
}

impl Making {
    fn new(backend: Arc<dyn Backend>, known: Entity<Known>, engine: &Entity<Engine>, cx: &mut Context<Self>) -> Self {
        let subscriptions = [
            cx.observe(&known, |making, _, cx| making.follow(cx)),
            cx.subscribe(engine, |making, _, _: &engine::Came, cx| making.can_look(cx)),
        ];
        let mut making = Self {
            backend,
            known,
            window: None,
            each: BTreeMap::new(),
            watching: None,
            _subscriptions: subscriptions,
        };
        making.follow(cx);
        making
    }

    pub(crate) fn backend(&self) -> &Arc<dyn Backend> {
        &self.backend
    }

    /// What is known of the plugin called `id`, if the person makes it.
    pub(crate) fn of(&self, id: &str) -> Option<&Made> {
        self.each.get(id)
    }

    /// Makes a `new` plugin, which the person works on from then on. What it may do they needn't be asked: it is theirs.
    pub(crate) fn make(&mut self, new: New, cx: &mut Context<Self>) -> Task<Result<(), Error>> {
        let (backend, id) = (self.backend.clone(), new.id.clone());
        let making = backend.make(new);
        cx.spawn(async move |this, cx| {
            making.await?;
            let found = backend.found(id.clone()).await;
            let may = found.and_then(|found| found.plugin.ok()).map(|plugin| plugin.may);
            this.update(cx, |this, cx| {
                // One that was called so before was another.
                this.each.remove(&id);
                let agreed = Agreed {
                    in_making: true,
                    ..Agreed::to(&may.unwrap_or_default(), None)
                };
                persistence::update_app(cx, |app| {
                    app.allowed_plugins.insert(id, agreed);
                });
                look_again(cx);
            })
            .ok();
            Ok(())
        })
    }

    /// Watches those that there are now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let ids = self.known.read(cx).in_making();
        if self.each.keys().eq(&ids) {
            return;
        }
        let mut before = std::mem::take(&mut self.each);
        for id in &ids {
            let made = before.remove(id).unwrap_or_else(|| {
                self.renew(id, cx);
                Made::default()
            });
            self.each.insert(id.clone(), made);
        }
        for id in before.into_keys() {
            self.says(&id, cx);
        }
        self.watching = (!ids.is_empty()).then(|| {
            let (changed, heard) = core_bridge::stream();
            let watching = self.backend.watch(ids, changed);
            cx.spawn(async move |this, cx| {
                let _watch = match watching.await {
                    Ok(watch) => watch,
                    Err(error) => return glint_core::crash::note(format_args!("couldn't watch the plugins: {error}")),
                };
                while let Ok(id) = heard.recv().await {
                    if this.update(cx, |making, cx| making.has_changed(&id, cx)).is_err() {
                        return;
                    }
                }
            })
        });
        cx.notify();
    }

    /// Has what lies beside the plugin called `id` for its maker be as this Glint has it.
    fn renew(&self, id: &str, cx: &Context<Self>) {
        let renewing = self.backend.renew(id.to_owned());
        let id = id.to_owned();
        cx.background_spawn(async move {
            if let Err(error) = renewing.await {
                glint_core::crash::note(format_args!("couldn't renew what is beside {id}: {error}"));
            }
        })
        .detach();
    }

    /// What runs plugins is here now, and looks at them too.
    fn can_look(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.each.keys().cloned().collect();
        for id in ids {
            self.renew(&id, cx);
            let is_waited_for = self.each.get(&id).is_some_and(|made| made.was_seen);
            if is_waited_for {
                self.look(&id, cx);
            }
        }
    }

    /// Something was saved in the folder of the plugin called `id`.
    fn has_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(made) = self.each.get_mut(id) else {
            return;
        };
        made.fault = None;
        look_again(cx);
        has_run(id, cx);
        thumbnail::draw_anew(id, cx);
        cx.emit(Changed(id.to_owned()));
        self.look(id, cx);
    }

    /// Looks at the plugin called `id`, unless that was done since Glint has started.
    pub(crate) fn look_first(&mut self, id: &str, cx: &mut Context<Self>) {
        let is_first = self
            .each
            .get(id)
            .is_some_and(|made| !made.was_seen && made.looks.is_none());
        if is_first {
            self.look(id, cx);
        }
    }

    /// Looks at the plugin called `id`.
    pub(crate) fn look(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(made) = self.each.get_mut(id) else {
            return;
        };
        let (steps, heard) = core_bridge::stream();
        let backend = self.backend.clone();
        let id = id.to_owned();
        made.was_seen = true;
        made.looks = Some(cx.spawn(async move |this, cx| {
            let plugin = backend.found(id.clone()).await.map(|found| found.plugin);
            let wrong = match plugin {
                Some(Err(why)) => Ok(vec![in_manifest(&why)]),
                // Without code it only starts programs.
                Some(Ok(plugin)) if plugin.main.is_some() => {
                    backend.check(id.clone(), AT_ONCE, steps).await.map(|()| {
                        std::iter::from_fn(|| heard.try_recv().ok())
                            .flat_map(|looked| looked.faults)
                            .collect()
                    })
                }
                _ => Ok(Vec::new()),
            };
            this.update(cx, |making, cx| making.has_looked(&id, wrong, cx)).ok();
        }));
        cx.notify();
    }

    /// The plugin called `id` was looked at, and this is `wrong` with it.
    fn has_looked(&mut self, id: &str, wrong: Result<Vec<Wrong>, Error>, cx: &mut Context<Self>) {
        let Some(made) = self.each.get_mut(id) else {
            return;
        };
        made.looks = None;
        made.trouble = None;
        match wrong {
            Ok(wrong) => made.wrong = wrong,
            Err(error) => {
                made.wrong = Vec::new();
                // It is said wherever a plugin is to run.
                let waits = matches!(error, Error::NoEngine);
                made.trouble = (!waits).then(|| error.to_string().into());
            }
        }
        self.says(id, cx);
        cx.notify();
    }

    fn has_failed(&mut self, id: &str, fault: Fault, cx: &mut Context<Self>) {
        let Some(made) = self.each.get_mut(id) else {
            return;
        };
        if made.fault.as_ref() != Some(&fault) {
            made.fault = Some(fault);
            self.says(id, cx);
            cx.notify();
        }
    }

    /// Says in the window what is wrong with the plugin called `id`, in place of what was said before.
    fn says(&self, id: &str, cx: &mut Context<Self>) {
        let Some(window) = self.window.and_then(|window| window(cx)) else {
            return;
        };
        let plugins = self.known.read(cx).plugins();
        let name = plugins.iter().find(|plugin| plugin.id == id);
        let name = name.map_or(id, |plugin| plugin.title()).to_owned();
        let notice = self.each.get(id).and_then(|made| made.notice(id, name));
        let id = SharedString::new(id);
        // Whoever told of it may have the window in hands.
        cx.defer(move |cx| {
            let is_seen = market::is_about(&id, cx);
            window
                .update(cx, |_, window, cx| match notice.filter(|_| !is_seen) {
                    Some(notice) => window.push_notification(notice, cx),
                    None => window.remove_notification1::<IsWrong>(id, cx),
                })
                .ok();
        });
    }
}

/// `why` the plugin's `plugin.json` can't be read, as what is wrong in that.
fn in_manifest(why: &NotRead) -> Wrong {
    let place = match why {
        NotRead::Fault(fault) => fault.place(),
        _ => None,
    };
    let (line, column) = place.unzip();
    Wrong {
        text: words(why).to_string(),
        file: Some(MANIFEST.to_owned()),
        line,
        column,
    }
}

impl Made {
    /// What is wrong with it, by the last look at it.
    pub(crate) fn wrong(&self) -> &[Wrong] {
        &self.wrong
    }

    /// Why nobody could look at it.
    pub(crate) fn trouble(&self) -> Option<&SharedString> {
        self.trouble.as_ref()
    }

    /// What went wrong when its code ran last for something without a page.
    pub(crate) fn fault(&self) -> Option<&Fault> {
        self.fault.as_ref()
    }

    /// Whether somebody looks at it now.
    pub(crate) fn is_looked_at(&self) -> bool {
        self.looks.is_some()
    }

    /// The notice of what is wrong with the plugin called `id`, which people know by its `name`.
    fn notice(&self, id: &str, name: String) -> Option<Notification> {
        let first = self.wrong.first().map(Fault::from);
        let count = self.wrong.len().max(1);
        let Fault { why, spot } = first.or_else(|| self.fault.clone())?;
        let name = isolate(name);
        let title = plural_sentence(count, "{name}: {n} fault", "{name}: {n} faults", &[("name", &name)]);
        let id = SharedString::new(id);
        let notice = Notification::error(isolate(why))
            .title(title)
            .id1::<IsWrong>(id.clone());
        Some(notice.action(move |_, _, _| edit_button("plugin-is-wrong-edit", &id, spot.clone())))
    }
}

impl Fault {
    /// A reason that has nothing to do with the code.
    pub(crate) fn new(why: impl Into<SharedString>) -> Self {
        Self {
            why: why.into(),
            spot: None,
        }
    }

    /// Where the fault is, for who makes the plugin called `plugin`. Nobody else has any use for it.
    pub(crate) fn spot_for(&self, plugin: &str, cx: &App) -> Option<Spot> {
        self.spot.clone().filter(|_| is_made(plugin, cx))
    }

    /// The button of this `id` that opens the code there.
    pub(crate) fn button(&self, id: &'static str, plugin: &str, cx: &App) -> Option<Button> {
        let spot = self.spot_for(plugin, cx)?;
        Some(edit_button(id, plugin, Some(spot)).outline().small())
    }
}

/// The button of this `id` that opens the code of the plugin called `plugin`, at `spot` if there is one.
pub(crate) fn edit_button(id: &'static str, plugin: &str, spot: Option<Spot>) -> Button {
    let plugin = plugin.to_owned();
    Button::new(id)
        .icon(IconName::Code)
        .label(t!("Open the code"))
        .on_click(move |_, window, cx| edit(&plugin, spot.clone(), window, cx))
}

impl From<&Stopped> for Fault {
    fn from(stopped: &Stopped) -> Self {
        let spot = match stopped {
            Stopped::BrokenAt(spot, _) => Some(spot.clone()),
            _ => None,
        };
        Self {
            why: stopped.to_string().into(),
            spot,
        }
    }
}

impl From<&Error> for Fault {
    fn from(error: &Error) -> Self {
        let spot = match error {
            Error::Stopped(stopped) => return stopped.into(),
            Error::NotRead | Error::NoCommand => Some(Spot {
                file: MANIFEST.to_owned(),
                line: 1,
                column: 1,
            }),
            _ => None,
        };
        Self {
            why: error.to_string().into(),
            spot,
        }
    }
}

impl From<&Wrong> for Fault {
    fn from(wrong: &Wrong) -> Self {
        let why = match wrong.place() {
            Some(place) => format!("{place}: {}", wrong.text),
            None => wrong.text.clone(),
        };
        Self {
            why: why.into(),
            spot: wrong.spot(),
        }
    }
}
