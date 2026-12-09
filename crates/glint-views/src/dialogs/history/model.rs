//! The history's model: the spans and filters, the service's answers and the problems that come instead.

use super::{DAY, DEBOUNCE, MAX};
use crate::dialogs::action_run::{CoreError, Fut, main_window};
use crate::kit::prelude::*;
use crate::{core_bridge, t};
use glint_core::host::AppHandle;
use glint_core::host::async_runtime::JoinError;
use glint_core::index::HistoryKind as Kind;
use glint_core::index::{HistoryAnswer, HistoryError};
use glint_model::format::now_ms;
use std::rc::Rc;
use std::sync::Arc;

/// The span the dialog looks back over. The default is a week.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Day,
    Week,
    Month,
}

impl Span {
    /// The three buttons, in order.
    pub const ALL: [Span; 3] = [Span::Day, Span::Week, Span::Month];

    /// How far back, in milliseconds.
    pub fn millis(self) -> i64 {
        match self {
            Self::Day => DAY,
            Self::Week => 7 * DAY,
            Self::Month => 30 * DAY,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
        }
    }

    pub(super) fn title(self) -> SharedString {
        match self {
            Self::Day => t!("The last 24 hours"),
            Self::Week => t!("The last 7 days"),
            Self::Month => t!("The last 30 days: all that's kept"),
        }
    }
}

/// Which kinds of change the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Everything,
    Deleted,
    MovedAndRenamed,
    RecycleBin,
}

impl Filter {
    /// The four chips, in order.
    pub const ALL: [Filter; 4] = [
        Filter::Everything,
        Filter::Deleted,
        Filter::MovedAndRenamed,
        Filter::RecycleBin,
    ];

    /// Whether the filter shows a change of `kind`.
    #[must_use]
    pub fn keeps(self, kind: Kind) -> bool {
        match self {
            Self::Everything => true,
            Self::Deleted => matches!(kind, Kind::Deleted | Kind::Emptied),
            Self::MovedAndRenamed => matches!(kind, Kind::Moved | Kind::Renamed),
            Self::RecycleBin => matches!(kind, Kind::Recycled | Kind::Restored | Kind::Emptied),
        }
    }

    pub(super) fn label(self) -> SharedString {
        match self {
            Self::Everything => t!("Everything"),
            Self::Deleted => t!("Deleted"),
            Self::MovedAndRenamed => t!("Moved and renamed"),
            Self::RecycleBin => t!("Recycle Bin"),
        }
    }
}

/// Why the service gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The instant search service running is from before this history (update it).
    TooOld,
    /// Instant search isn't on (turn it on).
    Off,
    /// Anything else, with the reason, which is shown as it came.
    Other(SharedString),
}

impl From<HistoryError> for Problem {
    fn from(error: HistoryError) -> Self {
        match error {
            HistoryError::TooOld => Self::TooOld,
            HistoryError::Off => Self::Off,
            error => Self::Other(error.to_string().into()),
        }
    }
}

/// A call that panicked or was stopped, shown with its reason.
impl From<JoinError> for Problem {
    fn from(error: JoinError) -> Self {
        Self::Other(error.to_string().into())
    }
}

/// Where the dialog gets its answers: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Source {
    /// Changes whose path has `query` in it, since `since` (Unix ms), at most `max` (`index_history`).
    pub answer: Arc<dyn Fn(String, i64, u32) -> Fut<HistoryAnswer, Problem> + Send + Sync>,
    /// Installs and starts instant search, after the administrator prompt (`index_enable`).
    pub enable: Arc<dyn Fn() -> Fut<(), CoreError> + Send + Sync>,
}

/// glint-core's history and instant search, as a [`Source`]. Needs the app handle, which the enable call
/// uses to find the main window.
#[must_use]
pub fn core_source(app: &AppHandle) -> Source {
    let enable_app = app.clone();
    Source {
        answer: Arc::new(|query: String, since: i64, max: u32| {
            Box::pin(async move {
                glint_core::index::index_history(query, glint_model::num::nearest_f64(since), max)
                    .await
                    .map_err(Problem::from)
            })
        }),
        enable: Arc::new(move || {
            let app = enable_app.clone();
            Box::pin(async move {
                let window = main_window::<CoreError>(&app)?;
                // `index_enable` is the installer's call, which reports its failure as text.
                glint_core::index::index_enable(window)
                    .await
                    .map(|_| ())
                    .map_err(CoreError::Failed)
            })
        }),
    }
}

/// The history the dialog shows: what was asked for, and the last answer. One lives in the dialog's view.
pub struct History {
    /// The part of a name, or a folder's path, the answer is narrowed to ("" for everything).
    query: String,
    span: Span,
    /// Shared, so the dialog's day list can keep it without copying up to 5,000 events.
    answer: Option<Rc<HistoryAnswer>>,
    /// Counts the answers that have come back (good or not). The dialog rebuilds its list when this changes.
    generation: u64,
    problem: Option<Problem>,
    loading: bool,
    source: Source,
    /// The load under way. Starting another drops it, so a late answer never lands over a newer one.
    load_task: Option<Task<()>>,
    /// The wait after typing, until the search goes to the service.
    typing_task: Option<Task<()>>,
}

impl History {
    /// A history that asks `source` for `query` over the default span once [`History::load`] runs.
    #[must_use]
    pub fn new(source: Source, query: String) -> Self {
        Self {
            query,
            span: Span::Week,
            answer: None,
            generation: 0,
            problem: None,
            loading: false,
            source,
            load_task: None,
            typing_task: None,
        }
    }

    /// The part of a name the answer is narrowed to.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// How far back the answer goes.
    #[must_use]
    pub fn span(&self) -> Span {
        self.span
    }

    /// The last answer, shared (a clone of the pointer, not of the events).
    #[must_use]
    pub fn answer_shared(&self) -> Option<Rc<HistoryAnswer>> {
        self.answer.clone()
    }

    /// How many answers have come back so far (see the field). Equal numbers mean the same answer.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Why there's no answer, if there isn't one.
    #[must_use]
    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// Whether a load is under way.
    #[must_use]
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Asks the service for the history now. The old answer stays on screen, dimmed, until the new one arrives.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.problem = None;
        cx.notify();
        let since = now_ms() - self.span.millis();
        let read = (self.source.answer)(self.query.clone(), since, MAX);
        self.load_task = Some(cx.spawn(async move |this, cx| {
            let result = core_bridge::call(read).await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.generation = this.generation.wrapping_add(1);
                match result {
                    Ok(answer) => this.answer = Some(Rc::new(answer)),
                    Err(problem) => {
                        this.answer = None;
                        this.problem = Some(problem);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The search box changed to `text`. The search goes to the service once typing has paused for a moment.
    pub fn set_typed(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.query {
            self.typing_task = None;
            return;
        }
        self.typing_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                this.query = text;
                this.load(cx);
            });
        }));
    }

    /// Looks back over another span, and asks again.
    pub fn set_span(&mut self, span: Span, cx: &mut Context<Self>) {
        self.span = span;
        self.load(cx);
    }

    /// Turns instant search on (or updates it), then asks for the history. The task says whether that worked, so
    /// the dialog can tell the person when it didn't.
    pub fn enable(&mut self, cx: &mut Context<Self>) -> Task<Result<(), CoreError>> {
        let turn_on = (self.source.enable)();
        cx.spawn(async move |this, cx| {
            let result = core_bridge::call(turn_on).await;
            if result.is_ok() {
                let _ = this.update(cx, History::load);
            }
            result
        })
    }
}
