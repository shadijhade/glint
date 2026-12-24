//! Where a file went that a search didn't find: up to three things of the searched place that were renamed, moved or
//! deleted in the last 30 days, with the searched words in the name they had, and a button that shows each where it is
//! now. The list and the grid show them under their page for a search that found nothing. While nothing is known, or
//! instant search is off, there is nothing to see.

use super::model::Span;
use super::rows::{Jump, jump_of};
use super::words::{day_heading, in_recycle_bin};
use super::{HistoryDialog, Source, core_source, open};
use crate::kit::prelude::*;
use crate::kit::{Arrival, arrives, fitted};
use crate::{core_bridge, t, theme};
use glint_core::index::HistoryEvent;
use glint_model::entries::{is_filter_term, is_marks_term, is_path_term, is_prop_term, terms};
use glint_model::format::now_ms;
use glint_model::location::{Location, Place};
use glint_model::paths::{base_name, path_key};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The most things that are told.
const MOST: usize = 3;
/// The most changes the service is asked for. It looks for a word in whole paths, so a folder's name brings along all
/// that was in it.
const MOST_ASKED: u32 = 500;
/// The height of the line over the changes, and of one change, in the text's size.
const HEADING: f32 = 2.;
const CHANGE: f32 = 3.5;

/// Where the answers come from. A test has none, unless it gives some with [`remember`].
fn source(cx: &App) -> Option<Source> {
    #[cfg(test)]
    if let Some(answers) = cx.try_global::<Answers>() {
        return Some(answers.0.clone());
    }
    cx.has_global::<core_bridge::Core>().then(core_source)
}

/// What is known of the things that a search looked for. It is asked once, as the page comes on screen, and an answer
/// that comes after the page went is dropped with it.
#[derive(Default)]
struct Known {
    changes: Rc<[HistoryEvent]>,
    _asking: Option<Task<()>>,
}

impl Known {
    fn ask(query: &str, scope: &Location, cx: &mut Context<Self>) -> Self {
        let words = words_of(query);
        // The longest word leaves out the most. A single letter is in every other name.
        let longest = words.iter().max_by_key(|word| word.chars().count());
        let (Some(longest), Some(source)) = (longest.filter(|word| word.chars().count() > 1), source(cx)) else {
            return Self::default();
        };
        let since = now_ms() - Span::Month.millis();
        let read = (source.answer)(longest.clone(), since, MOST_ASKED);
        let scope = scope.clone();
        let asking = cx.spawn(async move |this, cx| {
            // Instant search is off, or too old: then nothing is known.
            let Ok(answer) = core_bridge::call(read).await else {
                return;
            };
            let changes = about(&answer.events, &words, &scope);
            if changes.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                this.changes = changes.into();
                cx.notify();
            })
            .ok();
        });
        Self {
            changes: Rc::default(),
            _asking: Some(asking),
        }
    }
}

/// What a name must have to be what `query` looks for, in lower case: its words, and the parts of those with wildcards.
/// Its filters and paths say nothing of a name that is gone.
fn words_of(query: &str) -> Vec<String> {
    terms(query)
        .iter()
        .filter(|term| {
            let term = term.as_str();
            !(is_filter_term(term) || is_prop_term(term) || is_marks_term(term) || is_path_term(term))
        })
        .flat_map(|term| term.split(['*', '?']))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The last changes of up to [`MOST`] things that were in `scope` with all of `words` in their name. `events` come
/// newest first.
fn about(events: &[HistoryEvent], words: &[String], scope: &Location) -> Vec<HistoryEvent> {
    let base = path_key(&scope.text());
    let everywhere = scope.is_this_pc();
    let wanted = |path: &str| {
        let name = base_name(path).to_lowercase();
        let below = everywhere || Path::new(&path_key(path)).starts_with(&base);
        below && words.iter().all(|word| name.contains(word.as_str()))
    };
    let mut told = HashSet::new();
    events
        .iter()
        .filter(|event| !event.burst)
        .filter(|event| {
            // Something in the Recycle Bin has a name of Windows' own there.
            let before = event.was.as_deref().unwrap_or(&event.path);
            // What is still there under such a name didn't go: the search left it out, and says so.
            let gone = !event.now.as_deref().is_some_and(wanted);
            wanted(before) && gone && told.insert(path_key(event.now.as_deref().unwrap_or(before)))
        })
        .take(MOST)
        .cloned()
        .collect()
}

/// Where the button of `event` leads: into the Recycle Bin for what is there, from where it is restored.
fn way_to(event: &HistoryEvent) -> Option<Jump> {
    let Some(now) = event.now.as_deref().filter(|now| in_recycle_bin(now)) else {
        return jump_of(event);
    };
    Some(Jump {
        folder: Location::Place(Place::RecycleBin),
        select: Some(PathBuf::from(now)),
        icon: IconName::Trash,
        title: t!("Recycle Bin"),
    })
}

/// What became of the things that a search for `query` in `scope` didn't find. It takes the room under what the page
/// says: with as much room above that, nothing moves when the changes come.
#[derive(IntoElement)]
pub(crate) struct WhereItWent {
    query: String,
    scope: Location,
}

impl WhereItWent {
    /// What became of the things that `query` looked for in `scope`.
    pub(crate) fn of(query: &str, scope: &Location) -> Self {
        Self {
            query: query.to_owned(),
            scope: scope.clone(),
        }
    }
}

impl RenderOnce for WhereItWent {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { query, scope } = self;
        let key = SharedString::from(format!("where-it-went {query} {}", scope.text()));
        let known = window.use_keyed_state(key, cx, |_, cx| Known::ask(&query, &scope, cx));
        let changes = known.read(cx).changes.clone();
        fitted(move |bounds, _, cx| {
            let rem = theme::rem_size(cx);
            let mut left = bounds.size.height - rem * HEADING;
            let fits = changes.iter().take_while(|_| {
                left -= rem * CHANGE;
                left >= px(0.)
            });
            match fits.count() {
                0 => div().into_any_element(),
                fits => told(&changes[..fits], query, cx),
            }
        })
        .flex_1()
        .min_h_0()
        .w_full()
    }
}

/// The changes under their heading, which has the way to all of them.
fn told(changes: &[HistoryEvent], query: String, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    let now = now_ms();
    // For translators: the heading over up to three items, on the page of a search that found nothing.
    let heading = t!("Moved or deleted in the last 30 days");
    let block = col()
        .id("where-it-went")
        .role(Role::Group)
        .aria_label(heading.clone())
        .test_support()
        .w_full()
        .max_w(rems(34.))
        .text_start()
        .child(
            row_start()
                .h(rems(HEADING))
                .px(space(2.))
                .items_center()
                .justify_between()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(heading)
                .child(
                    Button::new("where-it-went-all")
                        .ghost()
                        .xsmall()
                        .label(t!("Show all"))
                        .on_click(move |_, window, cx| open(window, cx, &query)),
                ),
        )
        .children(changes.iter().enumerate().map(|(index, event)| {
            let day = day_heading(event.time, now);
            HistoryDialog::event_row(index, event, day, way_to(event), false, t)
        }));
    row()
        .size_full()
        .items_start()
        .justify_center()
        .child(arrives("where-it-went-in", block, Arrival::fade()))
        .into_any_element()
}

#[cfg(test)]
struct Answers(Source);

#[cfg(test)]
impl Global for Answers {}

/// A minute ago this was done to `path`, which is at `now` since, or nowhere.
#[cfg(test)]
fn went(kind: glint_core::index::HistoryKind, path: &str, now: Option<&str>) -> HistoryEvent {
    HistoryEvent {
        time: now_ms() - 60_000,
        kind,
        dir: false,
        path: path.into(),
        to: now.map(Into::into),
        was: None,
        now: now.map(Into::into),
        items: 0,
        burst: false,
    }
}

/// In this test, instant search knows that `path` was moved to `now`, whatever it is asked.
#[cfg(test)]
pub(crate) fn remember(path: &str, now: &str, cx: &mut App) {
    let answer = glint_core::index::HistoryAnswer {
        events: vec![went(glint_core::index::HistoryKind::Moved, path, Some(now))],
        limited: false,
        oldest: 0,
        elapsed: 1.,
    };
    cx.set_global(Answers(Source {
        answer: std::sync::Arc::new(move |_, _, _| {
            let answer = answer.clone();
            Box::pin(async move { Ok(answer) })
        }),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::index::HistoryKind as Kind;

    const NONE: [String; 0] = [];

    fn event(kind: Kind, path: &str) -> HistoryEvent {
        went(kind, path, None)
    }

    fn gone_to(kind: Kind, path: &str, now: &str) -> HistoryEvent {
        went(kind, path, Some(now))
    }

    fn told(events: &[HistoryEvent], query: &str, scope: &str) -> Vec<String> {
        let scope = Location::parse(scope);
        let about = about(events, &words_of(query), &scope);
        about.into_iter().map(|event| event.path).collect()
    }

    #[test]
    fn a_name_must_have_a_querys_words_and_not_its_filters() {
        assert_eq!(words_of("Report 2024 ext:pdf size:>1mb label:red"), ["report", "2024"]);
        assert_eq!(words_of(r#""final version" *.docx"#), ["final version", ".docx"]);
        assert_eq!(words_of(r"ext:pdf path:docs src\lib taken:2024 *"), NONE);
    }

    #[test]
    fn it_tells_what_was_in_the_searched_place_under_such_a_name() {
        let events = [
            event(Kind::Deleted, r"C:\docs\old\Report.docx"),
            event(Kind::Deleted, r"C:\docs\notes.txt"),
            // Its folder has the word, not its name.
            event(Kind::Deleted, r"C:\docs\report\cover.png"),
            event(Kind::Deleted, r"D:\report.docx"),
            event(Kind::Deleted, r"C:\docs2\report.docx"),
            gone_to(Kind::Renamed, r"C:\docs\report draft.docx", r"C:\docs\final.docx"),
        ];
        let here = [r"C:\docs\old\Report.docx", r"C:\docs\report draft.docx"];
        assert_eq!(told(&events, "report", r"C:\docs"), here);
        assert_eq!(told(&events, "report draft", r"C:\docs"), [here[1]]);
        assert_eq!(told(&events, "report", "").len(), 3, "three at most, from every drive");
        assert_eq!(told(&events, "report", r"D:\"), [r"D:\report.docx"]);
        assert_eq!(told(&events, "invoice", ""), NONE);
    }

    #[test]
    fn what_is_in_the_recycle_bin_goes_by_the_name_it_had() {
        let there = r"C:\$Recycle.Bin\S-1\$RABC.docx";
        let recycled = gone_to(Kind::Recycled, r"C:\docs\report.docx", there);
        let emptied = HistoryEvent {
            was: Some(r"C:\docs\report old.docx".into()),
            ..event(Kind::Emptied, there)
        };
        assert_eq!(told(&[emptied, recycled.clone()], "report", r"C:\docs").len(), 2);
        let way = way_to(&recycled).unwrap();
        assert_eq!(way.folder, Location::Place(Place::RecycleBin));
        assert_eq!(way.select, Some(PathBuf::from(there)));
    }

    #[test]
    fn it_is_silent_about_what_is_still_there_and_tells_each_thing_once() {
        let hidden = gone_to(Kind::Renamed, r"C:\docs\report.docx", r"C:\docs\.report.docx");
        assert_eq!(told(&[hidden], "report", r"C:\docs"), NONE);
        let burst = HistoryEvent {
            burst: true,
            ..event(Kind::Deleted, r"C:\docs\reports")
        };
        assert_eq!(told(&[burst], "report", r"C:\docs"), NONE);
        let now = r"D:\archive\final.docx";
        let moved_on = HistoryEvent {
            to: Some(r"C:\docs\report b.docx".into()),
            ..gone_to(Kind::Renamed, r"C:\docs\report a.docx", now)
        };
        let last = gone_to(Kind::Moved, r"C:\docs\report b.docx", now);
        assert_eq!(
            told(&[last, moved_on], "report", r"C:\docs"),
            [r"C:\docs\report b.docx"]
        );
    }
}
