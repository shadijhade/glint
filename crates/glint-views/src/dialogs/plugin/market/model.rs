//! What the marketplace lists, what is installed, and what is under way with it.

use super::Backend;
use super::rows::names_of;
use crate::components::settings::widgets::{bad, good};
use crate::dialogs::{self, Question};
use crate::kit::prelude::*;
use crate::plugins::{look_again, needs_engine};
use crate::{core_bridge, i18n, persistence, t};
use glint_core::cancel::Cancellable as _;
use glint_core::plugins::Found;
use glint_core::plugins::market::{Error, List, Over};
use glint_model::num::{nearest_f32, nearest_f64};
use glint_model::plugins::market::{Offer, Origin, Standing};
use glint_model::plugins::{Agreed, Plugin};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How old the list can be when somebody comes to look at it, before it is asked for again.
const FRESH: Duration = Duration::from_mins(10);

/// How old it can be while nobody looks at it. That is about what the marketplace took back, and about updates.
const FRESH_ENOUGH: Duration = Duration::from_hours(24);

/// How long after Glint's start it is looked at for that, and how long after that again.
const FIRST_LOOK: Duration = Duration::from_mins(3);
const NEXT_LOOK: Duration = Duration::from_hours(1);

/// Says something in the main window.
pub type Tell = fn(&mut App, Notification);

/// Which plugins there are has changed, on this PC or in the marketplace.
pub(super) struct Changed;

impl EventEmitter<Changed> for Market {}

/// The marketplace, and the plugins on this PC.
pub(super) struct Market {
    backend: Arc<dyn Backend>,
    /// The last list there was.
    list: Option<List>,
    /// Reads or fetches the list, while that is under way.
    fetching: Option<Task<()>>,
    /// Why it couldn't be fetched the last time.
    trouble: Option<SharedString>,
    /// The plugins on this PC, by name.
    installed: Vec<Found>,
    /// Why they couldn't be read.
    unread: Option<SharedString>,
    /// Reads them. A later reading takes the place of an earlier one.
    reading: Option<Task<()>>,
    /// What is done with plugins now, by their ids.
    work: HashMap<String, Work>,
    /// Looks at the marketplace while nobody else does.
    watching: Option<Task<()>>,
    /// Says what the marketplace took back meanwhile.
    tell: Option<Tell>,
}

/// A plugin as it is shown: one that the marketplace offers, one on this PC, or one that is both.
#[derive(Clone, Copy)]
pub(super) struct Known<'a> {
    pub(super) offer: Option<&'a Offer>,
    pub(super) found: Option<&'a Found>,
    /// What it is on this PC.
    pub(super) standing: Standing,
}

impl<'a> Known<'a> {
    /// What its manifest says: that of the newest release, or else of what is on this PC, if that can be read.
    pub(super) fn plugin(&self) -> Option<&'a Plugin> {
        let here = || self.found.and_then(|found| found.plugin.as_ref().ok());
        self.offer.map(|offer| &offer.release.plugin).or_else(here)
    }

    /// What it is called. A folder whose manifest can't be read goes by its own name.
    pub(super) fn name(&self) -> SharedString {
        let folder = self.found.map(|found| found.id.as_str());
        let name = self.plugin().map(Plugin::title).or(folder);
        isolate(name.unwrap_or_default().to_owned())
    }
}

/// What is done with a plugin.
pub(super) enum Work {
    Installing(Coming),
    Removing,
}

/// A plugin that comes from the marketplace.
pub(super) struct Coming {
    /// How many bytes of it are there.
    got: u64,
    /// How many it has.
    of: u64,
    /// Ends it.
    stop: Arc<AtomicBool>,
}

impl Coming {
    /// Which part of it is there. `None` once all of it is, and it is unpacked.
    pub(super) fn part(&self) -> Option<f32> {
        (self.got < self.of).then(|| nearest_f32(nearest_f64(self.got) / nearest_f64(self.of)))
    }

    /// How many bytes of it are there, and how many it has.
    pub(super) fn bytes(&self) -> (u64, u64) {
        (self.got, self.of)
    }
}

impl Market {
    pub(super) fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            list: None,
            fetching: None,
            trouble: None,
            installed: Vec::new(),
            unread: None,
            reading: None,
            work: HashMap::new(),
            watching: None,
            tell: None,
        }
    }

    pub(super) fn backend(&self) -> &Arc<dyn Backend> {
        &self.backend
    }

    pub(super) fn list(&self) -> Option<&List> {
        self.list.as_ref()
    }

    pub(super) fn is_fetching(&self) -> bool {
        self.fetching.is_some()
    }

    /// Why the list is no newer than it is, or why there is none.
    pub(super) fn trouble(&self) -> Option<&SharedString> {
        self.trouble.as_ref()
    }

    /// The plugins on this PC, by name.
    pub(super) fn installed(&self) -> &[Found] {
        &self.installed
    }

    /// Why the plugins on this PC couldn't be read.
    pub(super) fn unread(&self) -> Option<&SharedString> {
        self.unread.as_ref()
    }

    /// The plugin with this id in the marketplace.
    pub(super) fn offer(&self, id: &str) -> Option<&Offer> {
        self.list.as_ref()?.index.offer(id)
    }

    /// The plugin with this id on this PC.
    pub(super) fn found(&self, id: &str) -> Option<&Found> {
        self.installed.iter().find(|found| found.id == id)
    }

    /// The plugin with this id as it is shown to somebody who looks at what is offered, or at what `is_here`. A folder that
    /// the person put here is no plugin of the marketplace's, even if one there has the same id.
    pub(super) fn known(&self, id: &str, is_here: bool) -> Known<'_> {
        let (offer, found) = (self.offer(id), self.found(id));
        let is_own = found.is_some_and(|found| found.origin == Origin::Folder);
        let (offer, found) = if is_own {
            (offer.filter(|_| !is_here), found.filter(|_| is_here))
        } else {
            (offer, found)
        };
        let standing = match (offer, found) {
            _ if is_own => Standing::Own,
            (Some(offer), _) => self.standing(offer),
            (None, Some(_)) => Standing::Installed,
            (None, None) => Standing::Absent,
        };
        Known { offer, found, standing }
    }

    /// What is done with the plugin with this id.
    pub(super) fn work(&self, id: &str) -> Option<&Work> {
        self.work.get(id)
    }

    /// What `offer` is on this PC.
    pub(super) fn standing(&self, offer: &Offer) -> Standing {
        offer.standing(self.found(&offer.id).map(|found| found.origin))
    }

    /// The plugins on this PC that there is a later release of.
    pub(super) fn updates(&self) -> impl Iterator<Item = &Offer> {
        let ids = self.installed.iter().map(|found| found.id.as_str());
        ids.filter_map(|id| self.offer(id))
            .filter(|offer| self.standing(offer) == Standing::Outdated)
    }

    /// Whether the person has to be asked before `offer` is installed: it may do something, and they agreed to that
    /// neither now nor when an earlier version came, or it needs something that Glint downloads first.
    pub(super) fn is_question(&self, offer: &Offer, cx: &App) -> bool {
        let plugin = &offer.release.plugin;
        if needs_engine(plugin, cx) {
            return true;
        }
        match self.agreed_before(offer, cx) {
            Some(before) => !before.is_enough_for(plugin),
            None => !plugin.may.is_empty() || plugin.starts_programs(),
        }
    }

    /// What the person agreed to when they installed or ran an earlier version of `offer`.
    pub(super) fn agreed_before<'a>(&self, offer: &Offer, cx: &'a App) -> Option<&'a Agreed> {
        let is_here = self.standing(offer) == Standing::Outdated;
        persistence::app(cx)?.allowed_plugins.get(&offer.id).filter(|_| is_here)
    }

    /// Somebody comes to look at it: has what is installed now, and a list that isn't old.
    pub(super) fn look(&mut self, cx: &mut Context<Self>) {
        self.read_installed(cx);
        if self.fetching.is_some() {
            return;
        }
        if self.list.is_some() {
            self.fetch_if_old(cx);
            return;
        }
        let kept = self.backend.kept();
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let kept = kept.await;
            this.update(cx, |this, cx| {
                this.fetching = None;
                this.list = kept;
                this.fetch_if_old(cx);
                cx.emit(Changed);
                cx.notify();
            })
            .ok();
        }));
    }

    fn fetch_if_old(&mut self, cx: &mut Context<Self>) {
        if !self.is_newer_than(FRESH) {
            self.fetch(cx);
        }
    }

    /// Has the list be as old as one can be. The time is Windows', which no test moves on.
    #[cfg(test)]
    pub(super) fn gets_old(&mut self) {
        if let Some(list) = &mut self.list {
            list.at = std::time::SystemTime::UNIX_EPOCH;
        }
    }

    /// Whether there is a list, and one that isn't older than `age`.
    fn is_newer_than(&self, age: Duration) -> bool {
        let list = self.list.as_ref();
        list.is_some_and(|list| list.at.elapsed().is_ok_and(|elapsed| elapsed < age))
    }

    /// Looks at the marketplace once a day, as long as a plugin from there is installed: it may have been taken back, which
    /// `tell` says, or there is a later release of it.
    pub(super) fn watch(&mut self, tell: Tell, cx: &mut Context<Self>) {
        self.tell = Some(tell);
        self.watching = Some(cx.spawn(async move |this, cx| {
            let mut wait = FIRST_LOOK;
            loop {
                cx.background_executor().timer(wait).await;
                wait = NEXT_LOOK;
                let Ok(looking) = this.update(cx, |this, cx| this.look_from_afar(cx)) else {
                    return;
                };
                looking.await;
            }
        }));
    }

    /// Fetches the list if a plugin of the marketplace is on this PC and the one there is is a day old.
    fn look_from_afar(&self, cx: &mut Context<Self>) -> Task<()> {
        let installed = self.backend.installed();
        let kept = self.list.is_none().then(|| self.backend.kept());
        cx.spawn(async move |this, cx| {
            let Ok(installed) = installed.await else {
                return;
            };
            if !installed.iter().any(|found| matches!(found.origin, Origin::Market(_))) {
                return;
            }
            let kept = match kept {
                Some(kept) => kept.await,
                None => None,
            };
            this.update(cx, |this, cx| {
                // Somebody can have come to look at it meanwhile.
                if this.list.is_none() {
                    this.list = kept;
                }
                this.has_read(installed, cx);
                if this.fetching.is_none() && !this.is_newer_than(FRESH_ENOUGH) {
                    this.fetch(cx);
                }
            })
            .ok();
        })
    }

    /// Fetches the list.
    pub(super) fn fetch(&mut self, cx: &mut Context<Self>) {
        let fetching = self.backend.fetch();
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let fetched = fetching.await;
            this.update(cx, |this, cx| {
                this.fetching = None;
                match fetched {
                    Ok(list) => {
                        this.list = Some(list);
                        this.trouble = None;
                        cx.emit(Changed);
                        // What was taken back with it is marked by now.
                        this.read_installed(cx);
                    }
                    Err(error) => this.trouble = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Reads which plugins are on this PC.
    pub(super) fn read_installed(&mut self, cx: &mut Context<Self>) {
        let reading = self.backend.installed();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| match read {
                Ok(found) => this.has_read(found, cx),
                Err(error) => {
                    this.unread = Some(error.to_string().into());
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// These plugins are on this PC. Says which of them the marketplace has taken back since the last time.
    fn has_read(&mut self, found: Vec<Found>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.installed, found);
        self.unread = None;
        look_again(cx);
        cx.emit(Changed);
        cx.notify();
        let Some(tell) = self.tell else {
            return;
        };
        for found in &self.installed {
            let was_fine = before.iter().any(|one| one.id == found.id && one.taken_back.is_none());
            if let Some(why) = found.taken_back.as_ref().filter(|_| was_fine) {
                let title = t!("{name} doesn't run anymore", name = isolate(found.name().to_owned()));
                let words = t!("It was taken out of the marketplace: {why}", why = isolate(why.clone()));
                tell(cx, Notification::warning(words).title(title));
            }
        }
    }

    /// Installs `offer`, or updates the plugin to it, which is `over` what may be there. The person agrees to what it may
    /// do. How it went is said in `window`.
    pub(super) fn install(&mut self, offer: Offer, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        if self.work.contains_key(&offer.id) {
            return;
        }
        let is_update = self.standing(&offer) == Standing::Outdated;
        let stop = Arc::<AtomicBool>::default();
        let (progress, heard) = core_bridge::stream();
        let release = offer.release.clone();
        let coming = Coming {
            got: 0,
            of: release.file.size,
            stop: stop.clone(),
        };
        self.work.insert(offer.id.clone(), Work::Installing(coming));
        cx.notify();
        let installing = self.backend.install(release, over, stop.clone(), progress);
        let id = offer.id.clone();
        cx.spawn(async move |this, cx| {
            while let Ok(mut got) = heard.recv().await {
                while let Ok(later) = heard.try_recv() {
                    got = later;
                }
                let heard = this.update(cx, |this, cx| this.has_come(&id, &stop, got, cx));
                if !heard.unwrap_or_default() {
                    break;
                }
            }
        })
        .detach();
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let answer = installing.await;
            this.update(cx, |this, cx| {
                this.work.remove(&offer.id);
                if let Ok(agreed) = &answer {
                    persistence::update_app(cx, |app| {
                        app.allowed_plugins.insert(offer.id.clone(), agreed.clone());
                    });
                    this.read_installed(cx);
                }
                cx.notify();
            })
            .ok();
            // A window that has closed has no one to tell.
            window
                .update(cx, |_, window, cx| match answer {
                    Ok(_) => say_installed(&offer, is_update, window, cx),
                    Err(Error::Changed) => ask_about_changed(this, offer, window, cx),
                    Err(error) if error.is_cancelled() => {}
                    Err(error) => {
                        let name = isolate(offer.name().to_owned());
                        bad(
                            window,
                            cx,
                            t!("Couldn't install {name}", name = name),
                            error.to_string(),
                        );
                    }
                })
                .ok();
        })
        .detach();
    }

    /// So much of the plugin called `id` has come. Whether what `stop` ends is still under way: what is heard of it can
    /// come after its end.
    fn has_come(&mut self, id: &str, stop: &Arc<AtomicBool>, bytes: u64, cx: &mut Context<Self>) -> bool {
        match self.work.get_mut(id) {
            Some(Work::Installing(coming)) if Arc::ptr_eq(&coming.stop, stop) => {
                coming.got = bytes;
                cx.notify();
                true
            }
            _ => false,
        }
    }

    /// Stops the install of the plugin with this id.
    pub(super) fn stop(&self, id: &str) {
        if let Some(Work::Installing(coming)) = self.work.get(id) {
            coming.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Updates every plugin whose update needs no question. The others wait for theirs.
    pub(super) fn update_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let updates: Vec<Offer> = self
            .updates()
            .filter(|offer| !self.is_question(offer, cx))
            .cloned()
            .collect();
        for offer in updates {
            self.install(offer, Over::Unchanged, window, cx);
        }
    }

    /// Removes the plugin with this id, which is called `name`.
    fn remove(&mut self, id: String, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.work.contains_key(&id) {
            return;
        }
        self.work.insert(id.clone(), Work::Removing);
        cx.notify();
        let removing = self.backend.remove(id.clone());
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let answer = removing.await;
            this.update(cx, |this, cx| {
                this.work.remove(&id);
                if answer.is_ok() {
                    persistence::update_app(cx, |app| {
                        app.allowed_plugins.remove(&id);
                    });
                }
                this.read_installed(cx);
                cx.notify();
            })
            .ok();
            window
                .update(cx, |_, window, cx| match answer {
                    Ok(()) => good(window, cx, t!("{name} is removed", name = name), None),
                    Err(error) => bad(window, cx, t!("Couldn't remove {name}", name = name), error.to_string()),
                })
                .ok();
        })
        .detach();
    }

    /// Switches the plugin with this id on or off.
    pub(super) fn switch(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.installed.iter_mut().find(|found| found.id == id) else {
            return;
        };
        // At once, so that the switch doesn't wait for the drive.
        found.is_on = on;
        cx.notify();
        let switching = self.backend.switch(id.to_owned(), on);
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let answer = switching.await;
            this.update(cx, Self::read_installed).ok();
            if let Err(error) = answer {
                window
                    .update(cx, |_, window, cx| {
                        let title = if on {
                            t!("Couldn't switch the plugin on")
                        } else {
                            t!("Couldn't switch the plugin off")
                        };
                        bad(window, cx, title, error.to_string());
                    })
                    .ok();
            }
        })
        .detach();
    }
}

/// Says that `offer` is there, and where what it adds is to be found.
fn say_installed(offer: &Offer, is_update: bool, window: &mut Window, cx: &mut App) {
    let name = isolate(offer.name().to_owned());
    let title = if is_update {
        t!("{name} is updated", name = name)
    } else {
        t!("{name} is installed", name = name)
    };
    let adds = (!is_update).then(|| where_it_is(&offer.release.plugin));
    good(window, cx, title, adds);
}

/// Which commands of `plugin` are in the right-click menus, or what else it adds where it has none.
fn where_it_is(plugin: &Plugin) -> SharedString {
    if plugin.commands.is_empty() {
        return t!("It adds: {names}", names = names_of(plugin));
    }
    let labels = plugin.commands.iter().map(|one| plugin.say(&one.command.label));
    let commands = i18n::join(&labels.collect::<Vec<_>>(), i18n::Separator::Comma);
    t!("In the right-click menus: {commands}", commands = commands)
}

/// Asks whether `offer` may take the place of a folder that somebody has changed.
fn ask_about_changed(market: WeakEntity<Market>, offer: Offer, window: &mut Window, cx: &mut App) {
    let name = isolate(offer.name().to_owned());
    dialogs::confirm(
        window,
        cx,
        t!("Replace the changed {name}?", name = name),
        t!("Its files were changed since it was installed. The folder with the changes goes to the Recycle Bin."),
        t!("Replace"),
        Question::Plain,
        move |window, cx| {
            let offer = offer.clone();
            market
                .update(cx, |market, cx| market.install(offer, Over::Changed, window, cx))
                .ok();
        },
    );
}

/// Asks before the plugin with this id is removed, which is called `name`.
pub(super) fn ask_to_remove(
    market: &Entity<Market>,
    id: String,
    name: SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    let market = market.downgrade();
    dialogs::confirm(
        window,
        cx,
        t!("Remove {name}?", name = name),
        t!("Everything the plugin has kept on this PC is deleted with it."),
        t!("Remove"),
        Question::Danger,
        move |window, cx| {
            let (id, name) = (id.clone(), name.clone());
            market.update(cx, |market, cx| market.remove(id, name, window, cx)).ok();
        },
    );
}
