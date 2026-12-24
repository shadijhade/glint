//! What the searches of plugins find for the text in the palette's box, in the list with the commands.
//!
//! They are asked once nobody has typed for a moment. What one found stays until it answers to the next text, so that the
//! list doesn't jump at each key.

use super::commands::{Command, Kind, Run, looks_like_path};
use super::{Palette, Row};
use crate::kit::prelude::*;
use crate::plugins::{self, Answer, Leads};
use glint_core::plugins::Error;
use glint_model::file_types::kind_of_name;
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use glint_model::plugins::{Plugin, Search, searches_for};
use std::time::Duration;

/// How long nobody types before the plugins are asked.
pub(super) const PAUSE: Duration = Duration::from_millis(150);

/// The searches that are for the text in the box.
#[derive(Default)]
pub(super) struct Searches {
    found: Vec<Found>,
    /// What asks them. A search ends with it.
    asks: Vec<Task<()>>,
}

/// A search and what it has found.
struct Found {
    plugin: Plugin,
    search: Search,
    /// The text it is asked for.
    words: SharedString,
    /// Whether it has yet to answer to that.
    is_asked: bool,
    answers: Vec<Command>,
}

impl Found {
    fn is_of(&self, plugin: &Plugin, search: &Search) -> bool {
        self.plugin.id == plugin.id && self.search.label == search.label
    }

    /// What stands above its answers: what they are, and whose if that says something more.
    fn heading(&self) -> SharedString {
        let (label, plugin) = (self.plugin.say(&self.search.label), self.plugin.title());
        if label == plugin {
            label.to_owned().into()
        } else {
            crate::i18n::join(&[label, plugin], crate::i18n::Separator::Dot).into()
        }
    }

    /// The line of its answer number `at`.
    fn line(&self, at: usize, answer: Answer) -> Command {
        let (icon, run) = match answer.leads_to {
            Leads::Item { path, is_folder: true } => (IconName::Folder, Run::Navigate(Location::from_path(path))),
            Leads::Item { path, .. } => {
                let kind = kind_of_name(base_name(&into_text(path.clone())));
                (kind_icon(kind.icon), Run::Open(path))
            }
            Leads::Function(function) => {
                let run = Run::Function {
                    plugin: Box::new(self.plugin.clone()),
                    title: answer.title.clone().into(),
                    function,
                };
                (IconName::Puzzle, run)
            }
        };
        let id = format!("found:{}:{}:{at}:{}", self.plugin.id, self.search.label, answer.title);
        let mut line = Command::new(id, answer.title, icon, Kind::Folder, run);
        line.detail = answer.detail.map(Into::into);
        line.found_for = Some(self.words.clone());
        line
    }
}

impl Searches {
    /// Whether the text begins with the keyword of one, and so is meant for that alone.
    pub(super) fn have_keyword(&self) -> bool {
        self.found.iter().any(|found| found.search.keyword.is_some())
    }

    /// Whether an answer is yet to come.
    pub(super) fn are_asked(&self) -> bool {
        self.found.iter().any(|found| found.is_asked)
    }

    /// The `results` and their `rows` with what was found: below them, or above them for a text that begins with the
    /// keyword of a search. Then nothing else is there until it has answered, as Enter would take that.
    pub(super) fn beside(&self, results: Vec<Command>, rows: Vec<Row>) -> (Vec<Command>, Vec<Row>) {
        let has_any = self.found.iter().any(|found| !found.answers.is_empty());
        if !self.have_keyword() {
            return self.found.iter().fold((results, rows), add);
        }
        let (mut all, mut lines) = self.found.iter().fold((vec![], vec![]), add);
        if !self.are_asked() {
            if has_any && !results.is_empty() {
                lines.push(Row::Header("Glint".into()));
            }
            let first = all.len();
            lines.extend(rows.into_iter().map(|row| match row {
                Row::Item(at) => Row::Item(first + at),
                heading @ Row::Header(_) => heading,
            }));
            all.extend(results);
        }
        (all, lines)
    }
}

/// The results and their rows, with those of `found` after them.
fn add((mut results, mut rows): (Vec<Command>, Vec<Row>), found: &Found) -> (Vec<Command>, Vec<Row>) {
    if !found.answers.is_empty() {
        rows.push(Row::Header(found.heading()));
        rows.extend((results.len()..).map(Row::Item).take(found.answers.len()));
        results.extend(found.answers.iter().cloned());
    }
    (results, rows)
}

impl Palette {
    /// Has the plugins asked that answer to the text in the box, once nobody types.
    pub(super) fn ask_searches(&mut self, cx: &mut Context<Self>) {
        let known = plugins::known(cx);
        let known = known.read(cx);
        let mut before = std::mem::take(&mut self.searches.found);
        let wanted = if self.inputs.in_dialog || self.sending.is_some() || looks_like_path(&self.query) {
            Vec::new()
        } else {
            let may_run = known.plugins().iter().filter(|plugin| known.may_run(plugin));
            searches_for(may_run, &self.query)
        };
        self.searches.found = wanted
            .into_iter()
            .map(|(plugin, search, words)| {
                let at = before.iter().position(|found| found.is_of(plugin, search));
                Found {
                    plugin: plugin.clone(),
                    search: search.clone(),
                    words: words.to_owned().into(),
                    is_asked: true,
                    answers: at.map(|at| before.swap_remove(at).answers).unwrap_or_default(),
                }
            })
            .collect();
        self.searches.asks.clear();
        if self.searches.found.is_empty() {
            return;
        }
        self.searches.asks.push(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update(cx, Self::ask_now).ok();
        }));
    }

    /// Asks them all at once: a slow one keeps no other waiting.
    fn ask_now(&mut self, cx: &mut Context<Self>) {
        let backend = plugins::backend(cx);
        let ask = |(at, found): (usize, &Found)| {
            let (plugin, label) = (found.plugin.id.clone(), found.search.label.clone());
            let agreed = plugins::agreed_to(&plugin, cx);
            let asked = backend.search(plugin, label, found.words.to_string(), agreed);
            cx.spawn(async move |this, cx| {
                let answered = asked.await;
                this.update(cx, |this, cx| this.has_found(at, answered, cx)).ok();
            })
        };
        self.searches.asks = self.searches.found.iter().enumerate().map(ask).collect();
    }

    /// Search number `at` has `answered`. One that couldn't has found nothing, and the plugin's log says why.
    fn has_found(&mut self, at: usize, answered: Result<Option<Vec<Answer>>, Error>, cx: &mut Context<Self>) {
        let Some(found) = self.searches.found.get_mut(at) else {
            return;
        };
        let answers = answered.ok().flatten().unwrap_or_default();
        found.is_asked = false;
        found.answers = answers
            .into_iter()
            .enumerate()
            .map(|(at, answer)| found.line(at, answer))
            .collect();
        self.remake_in_place(cx);
    }
}
