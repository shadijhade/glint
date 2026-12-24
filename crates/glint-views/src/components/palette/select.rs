//! Ctrl+K selects in the folder shown: "select *.tmp" and "select pdfs from last week" have a line that says how many
//! items that is, and Enter selects them.

use super::Palette;
use super::commands::{Command, Kind, Run};
use crate::explorer::{RowFileMarks, Rows, Selection, matching};
use crate::kit::prelude::*;
use crate::t;
use glint_model::entries::{is_filter_term, is_marks_term, terms};
use glint_model::format::{now_ms, plural_sentence};
use glint_model::keyboard::as_meant;
use glint_model::plain::plain_query_with;
use glint_model::text::{is_space, trim};

/// Up to this many rows are looked through while the person types. More of them are looked through in the background.
pub(super) const MOST_AT_ONCE: usize = 50_000;

/// The rows that can be selected, as they were when the palette opened.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    /// The rows.
    pub rows: Rows,
    /// Their marks, once they are read.
    pub marks: Option<RowFileMarks>,
    /// Those selected already.
    pub selection: Selection,
}

/// What the text in the box asks to select.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    /// As the search box would have it.
    pub(super) query: String,
    /// How the words were read.
    pub(super) read_as: SharedString,
    now: i64,
}

impl Wanted {
    /// What `text` asks for: the words after "select", or a pattern or a filter alone. `labels` has the labels' names.
    pub(super) fn of(text: &str, labels: &[&str], now: i64) -> Option<Wanted> {
        let text = trim(text);
        let words = after_the_verb(text).or_else(|| is_a_pattern(text).then_some(text))?;
        let words = as_meant(words, labels);
        let (query, read_as) = match plain_query_with(&words, labels) {
            Some(plain) => {
                let read_as = crate::i18n::join(&plain.chips, crate::i18n::Separator::Dot);
                // A folder whose name ends in ".jpg" is no photo.
                let is_a_kind = terms(&plain.query).iter().any(|term| term.starts_with("ext:"));
                let files = if is_a_kind { " file:" } else { "" };
                (format!("{}{files}", plain.query), read_as)
            }
            None => (words.to_string(), words.into_owned()),
        };
        Some(Wanted {
            query,
            read_as: read_as.into(),
            now,
        })
    }

    /// How many of the rows fit, and how many of those aren't selected yet.
    fn count(&self, shown: &Shown) -> (usize, usize) {
        let found = matching(&shown.rows, shown.marks.as_ref(), &self.query, self.now);
        let new = found.iter().filter(|row| !shown.selection.contains(&row.path));
        (found.len(), new.count())
    }

    /// The lines for `all` that fit: to select them, and to add the `new` ones to the items that are selected already.
    fn lines(&self, all: usize, new: usize, has_selection: bool) -> Vec<Command> {
        let line = |id: &str, label: String, add: bool| {
            let run = Run::Select {
                query: self.query.clone(),
                now: self.now,
                add,
            };
            let mut line = Command::new(id, label, IconName::ListChecks, Kind::Action, run);
            line.detail = Some(self.read_as.clone());
            line
        };
        let mut lines = Vec::new();
        if all > 0 {
            // For translators: in Ctrl+K, after “select *.tmp” was typed: Enter selects that many items.
            let says = plural_sentence(all, "Select {n} item", "Select {n} items", &[]);
            lines.push(line("select-matching", says, false));
        }
        if new > 0 && has_selection {
            // For translators: under “Select 14 items” in Ctrl+K. What is selected already stays selected.
            let says = plural_sentence(
                new,
                "Add {n} item to the selection",
                "Add {n} items to the selection",
                &[],
            );
            lines.push(line("select-more", says, true));
        }
        lines
    }
}

/// The words after "select", in English or in the interface's language.
fn after_the_verb(text: &str) -> Option<&str> {
    let (verb, words) = text.split_once(is_space)?;
    let verb = verb.to_lowercase();
    let is_verb = verb == "select" || verb == t!("Select").to_lowercase();
    is_verb.then(|| trim(words)).filter(|words| !words.is_empty())
}

/// Whether `text` can't be the name of a command or a folder: it has a wildcard, or a filter such as `ext:pdf`.
fn is_a_pattern(text: &str) -> bool {
    let is_filter = |term: &String| is_filter_term(term) || is_marks_term(term);
    !super::commands::looks_like_path(text) && (text.contains(['*', '?']) || terms(text).iter().any(is_filter))
}

impl Palette {
    /// Looks for the rows that the text in the box asks to select. In a big folder their lines come a little later, and a
    /// newer text ends the looking.
    pub(super) fn look_for_rows(&mut self, cx: &mut Context<Self>) {
        self.selects.clear();
        self.looks_for_rows = None;
        let labels: Vec<&str> = self.labels.iter().map(String::as_str).collect();
        let wanted = Wanted::of(&self.query, &labels, now_ms()).filter(|_| self.sending.is_none());
        let Some(wanted) = wanted else { return };
        let shown = self.inputs.shown.clone();
        let has_selection = !shown.selection.is_empty();
        if shown.rows.len() <= MOST_AT_ONCE {
            let (all, new) = wanted.count(&shown);
            self.selects = wanted.lines(all, new, has_selection);
            return;
        }
        self.looks_for_rows = Some(cx.spawn(async move |this, cx| {
            let counting = cx.background_spawn(async move { (wanted.count(&shown), wanted) });
            let ((all, new), wanted) = counting.await;
            this.update(cx, |this, cx| {
                this.selects = wanted.lines(all, new, has_selection);
                this.looks_for_rows = None;
                this.remake_in_place(cx);
            })
            .ok();
        }));
    }

    /// `results` with the lines that select. They come first, but for a command whose name begins with the text.
    pub(super) fn with_selects(&self, mut results: Vec<Command>) -> Vec<Command> {
        if !self.selects.is_empty() {
            let typed = self.query.trim().to_lowercase();
            let begins = |name: &SharedString| name.to_lowercase().starts_with(&typed);
            let is_named = |row: &&Command| begins(&row.label) || row.english.as_ref().is_some_and(begins);
            let at = results.iter().take_while(is_named).count();
            results.splice(at..at, self.selects.iter().cloned());
        }
        results
    }
}
