//! Somebody who makes plugins, for tests: what is asked of glint-core for that, over one that is played.

use super::{Any, Arc, Backend, Channel, Error, Found, Fut, Looked, New, PathBuf, Spot, Step, init_with, set_made};
use crate::kit::prelude::*;
use crate::plugins::fake::lock;
use glint_core::plugins::NotRead;
use glint_model::plugins::Plugin;
use glint_model::plugins::check::Wrong;
use glint_model::plugins::market::Origin;
use std::collections::VecDeque;
use std::future::ready;
use std::sync::Mutex;

/// What was asked, and what is answered.
#[derive(Default)]
pub(crate) struct Fake {
    /// What was to be made.
    pub(crate) made: Mutex<Vec<New>>,
    /// Why nothing can be made.
    pub(crate) makes_not: Mutex<Option<Error>>,
    pub(crate) renewed: Mutex<Vec<String>>,
    /// Which plugins are watched, and who hears of them.
    watched: Mutex<Option<(Vec<String>, Channel<String>)>>,
    /// The one plugin that there is.
    found: Mutex<Option<Found>>,
    /// The looks that go on, the first of them first.
    looks: Mutex<VecDeque<Look>>,
    pub(crate) edited: Mutex<Vec<(String, Option<Spot>)>>,
    pub(crate) packed: Mutex<Vec<String>>,
    pub(crate) log: Mutex<Vec<String>>,
}

/// A look at a plugin.
pub(crate) struct Look {
    pub(crate) id: String,
    pub(crate) steps: &'static [Step],
    made: Channel<Looked>,
    ends: async_channel::Sender<Result<(), Error>>,
}

/// Somebody who makes no plugin yet. The app asks this from now on.
pub(crate) fn idle(cx: &mut App) -> Arc<Fake> {
    let fake = Arc::new(Fake::default());
    init_with(cx, fake.clone());
    fake
}

/// The plugin called `id` with this `manifest`, which the person makes. The app asks this from now on.
pub(crate) fn fake(id: &str, manifest: &str, cx: &mut App) -> Arc<Fake> {
    let fake = idle(cx);
    fake.has(id, manifest);
    set_made(id, true, cx);
    fake
}

/// What is wrong in a file.
pub(crate) fn wrong(file: &str, line: u32, text: &str) -> Wrong {
    Wrong {
        text: text.to_owned(),
        file: Some(file.to_owned()),
        line: Some(line),
        column: Some(1),
    }
}

impl Fake {
    /// The plugin called `id` has this `manifest` from now on, which may be none that Glint can read.
    pub(crate) fn has(&self, id: &str, manifest: &str) {
        *lock(&self.found) = Some(Found {
            id: id.to_owned(),
            plugin: Plugin::read(id, manifest).map_err(NotRead::Fault),
            origin: Origin::Folder,
            taken_back: None,
            is_on: true,
        });
    }

    /// The plugins that are watched.
    pub(crate) fn watched(&self) -> Vec<String> {
        let watched = lock(&self.watched);
        watched.as_ref().map(|(ids, _)| ids.clone()).unwrap_or_default()
    }

    /// Somebody saves a file of the plugin called `id`.
    pub(crate) fn saves(&self, id: &str, cx: &mut VisualTestContext) {
        let watched = lock(&self.watched);
        let (_, changed) = watched.as_ref().expect("some are watched");
        assert!(changed.send(id.to_owned()).is_ok(), "it is heard");
        drop(watched);
        cx.run_until_parked();
    }

    /// How many looks go on that somebody waits for.
    pub(crate) fn looks(&self) -> usize {
        let mut looks = lock(&self.looks);
        looks.retain(|look| !look.ends.is_closed());
        looks.len()
    }

    /// The first look that goes on has made this `step` and found these `faults`.
    pub(crate) fn finds(&self, step: Step, faults: Vec<Wrong>, cx: &mut VisualTestContext) {
        let looks = lock(&self.looks);
        let look = looks.front().expect("a look goes on");
        let looked = Looked {
            step,
            faults,
            passed: None,
            printed: None,
        };
        assert!(look.made.send(looked).is_ok(), "it is waited for");
        drop(looks);
        cx.run_until_parked();
    }

    /// That one has ended.
    pub(crate) fn ends(&self, how: Result<(), Error>, cx: &mut VisualTestContext) -> Look {
        let look = lock(&self.looks).pop_front().expect("a look goes on");
        assert!(look.ends.try_send(how).is_ok(), "it is waited for");
        cx.run_until_parked();
        look
    }

    /// All looks that go on make their steps and find nothing.
    pub(crate) fn finds_nothing(&self, cx: &mut VisualTestContext) {
        for look in std::mem::take(&mut *lock(&self.looks)) {
            for step in look.steps {
                let looked = Looked {
                    step: *step,
                    faults: Vec::new(),
                    passed: None,
                    printed: None,
                };
                // Nobody waits for one that was given up.
                look.made.send(looked).ok();
            }
            look.ends.try_send(Ok(())).ok();
        }
        cx.run_until_parked();
    }

    /// What was opened in the editor since this was asked last.
    pub(crate) fn edited(&self) -> Vec<(String, Option<Spot>)> {
        std::mem::take(&mut lock(&self.edited))
    }
}

impl Backend for Fake {
    fn make(&self, new: New) -> Fut<Result<PathBuf, Error>> {
        let place = PathBuf::from(r"C:\Data\plugins").join(&new.id);
        lock(&self.made).push(new);
        let answer = lock(&self.makes_not).take().map_or(Ok(place), Err);
        Box::pin(ready(answer))
    }

    fn renew(&self, id: String) -> Fut<Result<(), Error>> {
        lock(&self.renewed).push(id);
        Box::pin(ready(Ok(())))
    }

    fn watch(&self, ids: Vec<String>, changed: Channel<String>) -> Fut<Result<Box<dyn Any + Send>, Error>> {
        *lock(&self.watched) = Some((ids, changed));
        Box::pin(ready(Ok(Box::new(()) as Box<dyn Any + Send>)))
    }

    fn found(&self, id: String) -> Fut<Option<Found>> {
        let found = lock(&self.found).clone().filter(|found| found.id == id);
        Box::pin(ready(found))
    }

    fn check(&self, id: String, steps: &'static [Step], made: Channel<Looked>) -> Fut<Result<(), Error>> {
        let (ends, ended) = async_channel::bounded(1);
        lock(&self.looks).push_back(Look { id, steps, made, ends });
        Box::pin(async move { ended.recv().await.unwrap_or(Ok(())) })
    }

    fn edit(&self, id: String, spot: Option<Spot>, _: Option<PathBuf>) -> Fut<Result<(), Error>> {
        lock(&self.edited).push((id, spot));
        Box::pin(ready(Ok(())))
    }

    fn pack(&self, id: String) -> Fut<Result<PathBuf, Error>> {
        let zip = PathBuf::from(format!(r"C:\Data\sent\{id}-1.0.0.zip"));
        lock(&self.packed).push(id);
        Box::pin(ready(Ok(zip)))
    }

    fn log(&self, _: &str) -> Vec<String> {
        lock(&self.log).clone()
    }
}
