//! What plugins say of the items in the folders in sight, in a word or two behind their names, such as "new" for a file
//! that Git has no commit of. What one says of the folder itself stands beside its name in the pane's head.
//!
//! Whoever draws items reads it from here ([`PluginMarks::signs`]) and asks for nothing. Once a folder comes into sight, the
//! code of each plugin that has marks is asked about it, and again whenever the answer can be too old: something in the
//! folder has changed, the plugin did something, or the person comes back to Glint. Until then the old one stays.
//!
//! A list can do without marks. So a plugin that fails at them says nothing here but to who makes it, and none is asked
//! before the person has agreed to all that it does.

use super::{Known, Marks, agreed_to, backend, making};
use crate::explorer::{self, Explorer, ExplorerEvent, Tab};
use crate::kit::prelude::*;
use glint_core::plugins::Error;
use glint_model::location::Location;
use glint_model::plugins::{Mark, Plugin};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// How long a plugin's code rests before it is asked about the same folder again, at least, and how many times as long as
/// its last answer took. Where much is copied into a folder, that changes all the time.
const RESTS: Duration = Duration::from_secs(2);
const TIMES: u32 = 4;

/// A mark for this name, which no file can have, says that the code hasn't looked at all of the folder yet and has more marks
/// the next time (`glint_plugin::serve::MORE`).
const MORE: &str = "*";

/// How many answers are kept about folders that aren't in sight.
const MOST_ANSWERS: usize = 24;

/// The marks of plugins in the folders in sight. There is one of these (`plugins::marks`).
pub(crate) struct PluginMarks {
    known: Entity<Known>,
    /// The one whose folder came into sight last is at the end.
    answers: Vec<Answer>,
    _heard: Vec<Subscription>,
}

/// What one plugin says of one folder.
struct Answer {
    plugin: String,
    folder: PathBuf,
    /// By the names in lower case. That of the folder itself is `.`.
    marks: Arc<HashMap<String, Mark>>,
    is_seen: bool,
    /// Whether it can be too old, or was never there.
    is_old: bool,
    /// Whether the code didn't answer. It isn't asked again before the folder comes into sight once more, or the person or
    /// the plugin has done something about it.
    has_failed: bool,
    /// When the code can be asked again.
    rests_until: Instant,
    /// What waits until then, or for the answer. The call ends with this.
    waits: Option<Task<()>>,
}

/// What plugins say of the items in one folder, for whoever draws them.
#[derive(Clone, Default)]
pub(crate) struct Signs(Vec<Arc<HashMap<String, Mark>>>);

impl Signs {
    /// The marks on the item called `name`: at most one of each plugin.
    pub(crate) fn on(&self, name: &str) -> Vec<&Mark> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let name = name.to_lowercase();
        self.0.iter().filter_map(|marks| marks.get(&name)).collect()
    }

    /// Those on the folder itself.
    pub(crate) fn on_the_folder(&self) -> Vec<&Mark> {
        self.on(".")
    }
}

impl PluginMarks {
    pub(super) fn new(known: Entity<Known>, cx: &mut Context<Self>) -> Self {
        let mut heard = vec![cx.observe(&known, |this, _, cx| this.renew(|_| true, cx))];
        if let Some(explorer) = explorer::try_explorer(cx) {
            heard.push(cx.subscribe(&explorer, |this, explorer, event, cx| this.hear(&explorer, event, cx)));
        }
        let mut marks = Self {
            known,
            answers: Vec::new(),
            _heard: heard,
        };
        marks.look(cx);
        marks
    }

    /// What there is to say of the items in the folder at `location`.
    pub(crate) fn signs(&self, location: &Location) -> Signs {
        let Location::Disk(folder) = location else {
            return Signs::default();
        };
        let is_of = |answer: &&Answer| answer.folder == *folder && !answer.marks.is_empty();
        let mut answers: Vec<&Answer> = self.answers.iter().filter(is_of).collect();
        answers.sort_by(|a, b| a.plugin.cmp(&b.plugin));
        Signs(answers.into_iter().map(|answer| answer.marks.clone()).collect())
    }

    /// What the plugins say that `which` tells can be too old, and those of them that had failed are asked again.
    pub(super) fn renew(&mut self, which: impl Fn(&str) -> bool, cx: &mut Context<Self>) {
        for answer in self.answers.iter_mut().filter(|answer| which(&answer.plugin)) {
            (answer.is_old, answer.has_failed) = (true, false);
        }
        self.look(cx);
    }

    fn hear(&mut self, explorer: &Entity<Explorer>, event: &ExplorerEvent, cx: &mut Context<Self>) {
        match event {
            ExplorerEvent::ListingChanged { tab, same } => {
                if let Some(folder) = explorer.read(cx).tab(*tab).filter(|_| *same).and_then(folder_of) {
                    let answers = self.answers.iter_mut().filter(|answer| answer.folder == folder);
                    answers.for_each(|answer| answer.is_old = true);
                }
                self.look(cx);
            }
            // The view is another one while a tab shows what a search has found.
            ExplorerEvent::TabsChanged
            | ExplorerEvent::TabChanged(_)
            | ExplorerEvent::ViewChanged(_)
            | ExplorerEvent::TabClosed { .. } => self.look(cx),
            _ => {}
        }
    }

    /// Asks about the folders that are in sight, where that has to be, and about no others any more.
    fn look(&mut self, cx: &mut Context<Self>) {
        let known = self.known.read(cx);
        let has_marks = |plugin: &&Plugin| !plugin.marks.is_empty() && known.may_run(plugin);
        let plugins = known.plugins().iter().filter(has_marks);
        let plugins: Vec<String> = plugins.map(|plugin| plugin.id.clone()).collect();
        let folders = if plugins.is_empty() {
            Vec::new()
        } else {
            folders_in_sight(cx)
        };
        let before = self.answers.len();
        self.answers.retain(|answer| plugins.contains(&answer.plugin));
        if self.answers.len() < before {
            cx.notify();
        }
        for answer in &mut self.answers {
            answer.is_seen &= folders.contains(&answer.folder);
            if !answer.is_seen {
                answer.rests();
            }
        }
        for folder in &folders {
            for plugin in &plugins {
                self.comes_into_sight(plugin, folder, cx);
            }
        }
        let mut too_many = (self.answers.iter().filter(|answer| !answer.is_seen).count()).saturating_sub(MOST_ANSWERS);
        self.answers.retain(|answer| {
            let is_kept = answer.is_seen || too_many == 0;
            too_many -= usize::from(!is_kept);
            is_kept
        });
        self.go_on(cx);
    }

    /// The `folder` is in sight, for what the `plugin` says of it.
    fn comes_into_sight(&mut self, plugin: &str, folder: &Path, cx: &App) {
        let is_of = |answer: &Answer| answer.plugin == plugin && answer.folder == folder;
        let mut answer = match self.answers.iter().position(is_of) {
            Some(at) if self.answers[at].is_seen => return,
            Some(at) => self.answers.remove(at),
            None => Answer {
                plugin: plugin.to_owned(),
                folder: folder.to_owned(),
                marks: Arc::default(),
                is_seen: true,
                is_old: true,
                has_failed: false,
                rests_until: cx.background_executor().now(),
                waits: None,
            },
        };
        answer.is_seen = true;
        self.answers.push(answer);
    }

    /// Asks for all that is too old and in sight, or waits until it can.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        for answer in self.answers.iter_mut().filter(|answer| answer.is_wanted()) {
            let (plugin, folder) = (answer.plugin.clone(), answer.folder.clone());
            let rests = answer.rests_until.saturating_duration_since(now);
            if !rests.is_zero() {
                answer.waits = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(rests).await;
                    this.update(cx, |marks, cx| {
                        if let Some(answer) = marks.answer(&plugin, &folder) {
                            answer.waits = None;
                        }
                        marks.go_on(cx);
                    })
                    .ok();
                }));
                continue;
            }
            answer.is_old = false;
            let agreed = agreed_to(&plugin, cx);
            let answered = backend(cx).marks(plugin.clone(), folder.clone(), agreed);
            answer.waits = Some(cx.spawn(async move |this, cx| {
                let answered = answered.await;
                this.update(cx, |marks, cx| {
                    if let Err(error) = &answered {
                        making::has_failed(&plugin, error, cx);
                    }
                    if let Some(answer) = marks.answer(&plugin, &folder)
                        && answer.takes(answered, now, cx.background_executor().now())
                    {
                        cx.notify();
                    }
                    marks.go_on(cx);
                })
                .ok();
            }));
        }
    }

    fn answer(&mut self, plugin: &str, folder: &Path) -> Option<&mut Answer> {
        self.answers
            .iter_mut()
            .find(|answer| answer.plugin == plugin && answer.folder == folder)
    }
}

impl Answer {
    fn is_wanted(&self) -> bool {
        self.is_seen && self.is_old && !self.has_failed && self.waits.is_none()
    }

    /// Takes what the code said `now`, or why it said nothing, which it was asked for when it `began`. Tells whether the
    /// marks are others now. Where there are [`MORE`] to come it is asked again, and at once for as long as each answer has
    /// more than the last.
    fn takes(&mut self, answered: Result<Marks, Error>, began: Instant, now: Instant) -> bool {
        self.waits = None;
        self.rests_until = now + RESTS.max(now.saturating_duration_since(began) * TIMES);
        // Without an answer the old marks could be wrong.
        let marks = answered.ok().flatten();
        self.has_failed = marks.is_none();
        let mut marks = marks.unwrap_or_default();
        if marks.remove(MORE).is_some() {
            self.is_old = true;
            if marks.len() > self.marks.len() {
                self.rests_until = now;
            }
        }
        let is_other = *self.marks != marks;
        if is_other {
            self.marks = Arc::new(marks);
        }
        is_other
    }

    /// Nobody sees it. What it has can be too old once somebody does.
    fn rests(&mut self) {
        (self.is_old, self.has_failed, self.waits) = (true, false, None);
    }
}

/// The folders whose items are in sight.
fn folders_in_sight(cx: &App) -> Vec<PathBuf> {
    let Some(explorer) = explorer::try_explorer(cx) else {
        return Vec::new();
    };
    let explorer = explorer.read(cx);
    let tabs = explorer.visible_tabs().into_iter().filter_map(|id| explorer.tab(id));
    let mut folders: Vec<PathBuf> = tabs.filter_map(folder_of).map(Path::to_owned).collect();
    folders.sort();
    folders.dedup();
    folders
}

/// The folder whose items `tab` shows, if a plugin can be asked about it: it is on a disk, and text can name it.
fn folder_of(tab: &Tab) -> Option<&Path> {
    let Location::Disk(folder) = &tab.location else {
        return None;
    };
    let shows_items = tab.find.is_none() && tab.listing.is_some() && tab.location.keeper().is_none();
    (shows_items && folder.to_str().is_some()).then_some(folder)
}
