//! Instant search's state for the status bar: whether its service runs, which drives it is reading, and turning it on.
//!
//! The explorer doesn't hold the index (it isn't a folder), so this model does: it asks glint-core in the background,
//! asks again every second while a drive is being read (every five seconds on an error), and keeps the last answer
//! when a question fails. Tests give it a [`Source`] of their own.

use crate::core_bridge;
use crate::t;
use glint_core::cancel::CANCELLED;
use glint_core::host::async_runtime::JoinError;
use glint_core::index::{EnableError, UpdateError, VolumeState};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// How long to wait before asking again while a drive is being read.
const SCANNING_POLL: Duration = Duration::from_secs(1);
/// How long to wait before asking again after an error on a drive.
const ERROR_POLL: Duration = Duration::from_secs(5);

/// Where the service stands. The bar only says whether it can be turned on.
pub use glint_core::index::IndexState;

/// One drive the index covers, as the service reports it (`VolumeStatus`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// The drive, e.g. "C:".
    pub drive: String,
    /// The service is reading the drive (its state is "scanning").
    pub scanning: bool,
    /// The service couldn't index the drive.
    pub error: bool,
    /// Records read so far while scanning, of `progress_total`.
    pub progress: u64,
    pub progress_total: u64,
}

impl Volume {
    /// How far the scan is, in whole percent, when the total is known.
    #[must_use]
    pub fn percent(&self) -> Option<u64> {
        if self.progress_total == 0 {
            return None;
        }
        // Done in 128 bits: the product of two 64-bit counts doesn't fit in 64.
        let whole = u128::from(self.progress) * 100 / u128::from(self.progress_total);
        Some(u64::try_from(whole).unwrap_or(u64::MAX))
    }
}

/// What the service said when it was last asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub state: IndexState,
    /// The running service's version, when it runs.
    pub version: Option<String>,
    pub volumes: Vec<Volume>,
    pub error: Option<String>,
}

impl Index {
    /// Whether the status bar offers to turn instant search on: it isn't running.
    #[must_use]
    pub fn can_turn_on(&self) -> bool {
        matches!(self.state, IndexState::Off | IndexState::Stopped)
    }

    /// The first drive being read, if one is.
    #[must_use]
    pub fn scanning(&self) -> Option<&Volume> {
        self.volumes.iter().find(|v| v.scanning)
    }

    /// When to ask again: every second while a drive is read or none is listed yet, every five seconds after an error
    /// on one, and never otherwise. Only a running service is asked again.
    #[must_use]
    pub fn next_poll(&self) -> Option<Duration> {
        if self.state != IndexState::On {
            None
        } else if self.volumes.is_empty() || self.volumes.iter().any(|v| v.scanning) {
            Some(SCANNING_POLL)
        } else if self.volumes.iter().any(|v| v.error) {
            Some(ERROR_POLL)
        } else {
            None
        }
    }
}

/// glint-core's answer, as the status bar's [`Index`].
impl From<&glint_core::index::IndexInfo> for Index {
    fn from(info: &glint_core::index::IndexInfo) -> Self {
        Index {
            state: info.state,
            version: info.version.clone(),
            volumes: info
                .volumes
                .iter()
                .map(|v| Volume {
                    drive: v.volume.clone(),
                    scanning: v.state == VolumeState::Scanning,
                    error: v.state == VolumeState::Error,
                    progress: v.progress,
                    progress_total: v.progress_total,
                })
                .collect(),
            error: info.error.clone(),
        }
    }
}

/// Why a question to the service, or turning it on, failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IndexError {
    /// Windows' approval prompt was declined. Nothing is shown.
    #[error("{}", CANCELLED)]
    Cancelled,
    /// Turning it on needs the main window, as the prompt's owner.
    #[error("{}", t!("Glint's window isn't open"))]
    NoWindow,
    /// This build has no service to ask.
    #[error("{}", t!("Instant search isn't available here"))]
    Unavailable,
    /// The task that asks the service panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The service or its installer failed, and this says why.
    #[error("{0}")]
    Failed(String),
}

impl From<EnableError> for IndexError {
    /// A declined prompt is `Cancelled`; any other failure keeps its reason to show.
    fn from(error: EnableError) -> Self {
        match error {
            error if error.is_cancelled() => Self::Cancelled,
            EnableError::Task(error) => Self::Task(error),
            error => Self::Failed(error.to_string()),
        }
    }
}

impl From<UpdateError> for IndexError {
    fn from(error: UpdateError) -> Self {
        match error {
            UpdateError::Task(error) => Self::Task(error),
            UpdateError::Quiet(why) => Self::Failed(why.to_string()),
        }
    }
}

/// A question the model asks, answered on another thread.
pub type Fut = Pin<Box<dyn Future<Output = Result<Index, IndexError>> + Send>>;

/// Where the model's answers come from: glint-core in the app, a fake in tests.
#[derive(Clone)]
pub struct Source {
    /// Asks how the service does (`index_status`).
    pub status: Arc<dyn Fn() -> Fut + Send + Sync>,
    /// Turns it on, or starts it (`index_enable`, after Windows asks for administrator approval).
    pub enable: Arc<dyn Fn() -> Fut + Send + Sync>,
}

impl Source {
    /// glint-core's index, through the app's handle. Turning on needs this app's main window (its owner for
    /// Windows' approval prompt); without one the answer says so.
    #[must_use]
    pub fn core(app: glint_core::host::AppHandle) -> Source {
        use glint_core::host::Manager as _;
        let for_enable = app;
        Source {
            status: Arc::new(|| {
                Box::pin(async {
                    glint_core::index::index_status()
                        .await
                        .map(|info| Index::from(&info))
                        .map_err(|e| IndexError::Failed(e.to_string()))
                })
            }),
            enable: Arc::new(move || {
                let app = for_enable.clone();
                Box::pin(async move {
                    let window = app.window(core_bridge::MAIN).ok_or(IndexError::NoWindow)?;
                    glint_core::index::index_enable(window)
                        .await
                        .map(|info| Index::from(&info))
                        .map_err(IndexError::from)
                })
            }),
        }
    }

    /// For a status bar made before the app's index is wired: it says it can't be reached.
    #[must_use]
    pub fn unavailable() -> Source {
        let failed = || -> Fut { Box::pin(async { Err(IndexError::Unavailable) }) };
        Source {
            status: Arc::new(failed),
            enable: Arc::new(failed),
        }
    }
}

/// The source the status bars use, in a GPUI global.
struct SharedSource(Source);

impl Global for SharedSource {}

/// Start-up: the status bars read instant search through glint-core. Call after `core_bridge::init`; without core
/// the bars report the index as unavailable.
pub fn init(cx: &mut App) {
    if let Some(core) = cx.try_global::<core_bridge::Core>() {
        let app = core.app.clone();
        init_with(cx, Source::core(app));
    }
}

/// [`init`] with a source of your own (tests, tools).
pub fn init_with(cx: &mut App, source: Source) {
    cx.set_global(SharedSource(source));
}

/// The source the status bars use: the one [`init`] set, or [`Source::unavailable`] before it.
pub fn shared_source(cx: &App) -> Source {
    cx.try_global::<SharedSource>()
        .map_or_else(Source::unavailable, |shared| shared.0.clone())
}

struct SharedModel(Entity<IndexModel>);

impl Global for SharedModel {}

/// The one model of the index the status bar and both panes' This PC read, made (and asked) the first time one of
/// them needs it: each used to make its own, and each asked the service again while it was scanning.
pub fn shared_model(cx: &mut App) -> Entity<IndexModel> {
    if let Some(shared) = cx.try_global::<SharedModel>() {
        return shared.0.clone();
    }
    let source = shared_source(cx);
    let model = cx.new(move |_| IndexModel::new(source));
    model.update(cx, IndexModel::refresh);
    cx.set_global(SharedModel(model.clone()));
    model
}

/// The index as the status bar knows it: the last answer, and the questions under way.
pub struct IndexModel {
    source: Source,
    info: Option<Index>,
    /// A question is under way; another one waits for it.
    reading: bool,
    /// The next question, when the last answer asked for one. Replacing it cancels the older timer.
    poll: Option<Task<()>>,
}

impl IndexModel {
    /// A model that reads nothing until [`IndexModel::refresh`].
    #[must_use]
    pub fn new(source: Source) -> Self {
        IndexModel {
            source,
            info: None,
            reading: false,
            poll: None,
        }
    }

    /// The last answer; `None` until the service has been asked once.
    #[must_use]
    pub fn info(&self) -> Option<&Index> {
        self.info.as_ref()
    }

    /// Asks the service how it does, in the background. A question already under way isn't repeated.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        self.reading = true;
        let question = (self.source.status)();
        cx.spawn(async move |this, cx| {
            // Two layers, as core's runs go: the task may panic (outer Err), the service may not answer (inner Err).
            let answer = core_bridge::call(question).await;
            this.update(cx, |this, cx| {
                this.reading = false;
                // A failed question keeps the last answer, and stops asking.
                let next = match answer {
                    Ok(info) => {
                        let next = info.next_poll();
                        this.info = Some(info);
                        next
                    }
                    Err(_) => None,
                };
                this.schedule(next, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Turns instant search on (or starts it). The task resolves with what went wrong, if anything; the answer
    /// replaces the last one when it works.
    pub fn enable(&mut self, cx: &mut Context<Self>) -> Task<Result<(), IndexError>> {
        let question = (self.source.enable)();
        cx.spawn(async move |this, cx| {
            let answer = core_bridge::call(question).await?;
            this.update(cx, |this, cx| {
                let next = answer.next_poll();
                this.info = Some(answer);
                this.schedule(next, cx);
                cx.notify();
            })
            .ok();
            Ok(())
        })
    }

    /// Asks again after `delay`, or not at all when there is no delay.
    fn schedule(&mut self, delay: Option<Duration>, cx: &mut Context<Self>) {
        self.poll = delay.map(|delay| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                this.update(cx, IndexModel::refresh).ok();
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(state: &str, progress: u64, total: u64) -> Volume {
        Volume {
            drive: "C:".into(),
            scanning: state == "scanning",
            error: state == "error",
            progress,
            progress_total: total,
        }
    }

    fn on(volumes: Vec<Volume>) -> Index {
        Index {
            state: IndexState::On,
            version: Some("0.9.5".into()),
            volumes,
            error: None,
        }
    }

    #[test]
    fn core_reports_a_declined_prompt_as_cancelled_and_anything_else_as_failed() {
        use glint_core::index::ElevatedError;
        assert_eq!(
            IndexError::from(EnableError::Elevated(ElevatedError::Cancelled)),
            IndexError::Cancelled
        );
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let reason = denied.to_string();
        assert_eq!(
            IndexError::from(EnableError::Elevated(ElevatedError::Io(denied))),
            IndexError::Failed(reason.clone())
        );
        assert_eq!(IndexError::Failed(reason.clone()).to_string(), reason);
    }

    #[test]
    fn only_off_or_stopped_can_be_turned_on() {
        let offered = |state| Index {
            state,
            version: None,
            volumes: Vec::new(),
            error: None,
        };
        assert!(offered(IndexState::Off).can_turn_on());
        assert!(offered(IndexState::Stopped).can_turn_on());
        assert!(!offered(IndexState::On).can_turn_on());
        assert!(!offered(IndexState::Untrusted).can_turn_on());
    }

    #[test]
    fn progress_is_whole_percent_and_unknown_without_a_total() {
        assert_eq!(volume("scanning", 50, 100).percent(), Some(50));
        assert_eq!(volume("scanning", 2, 3).percent(), Some(66));
        assert_eq!(volume("scanning", 5, 0).percent(), None);
        assert_eq!(volume("scanning", u64::MAX, u64::MAX).percent(), Some(100));
    }

    #[test]
    fn the_scanning_drive_is_found_and_asked_about_every_second() {
        let index = on(vec![volume("ready", 0, 0), volume("scanning", 1, 4)]);
        assert_eq!(index.scanning().map(|v| v.drive.as_str()), Some("C:"));
        assert_eq!(index.next_poll(), Some(SCANNING_POLL));
        // No drive listed yet is still being read.
        assert_eq!(on(Vec::new()).next_poll(), Some(SCANNING_POLL));
    }

    #[test]
    fn an_error_is_asked_about_every_five_seconds_and_a_quiet_service_not_at_all() {
        assert_eq!(on(vec![volume("error", 0, 0)]).next_poll(), Some(ERROR_POLL));
        assert_eq!(on(vec![volume("ready", 0, 0)]).next_poll(), None);
        let stopped = Index {
            state: IndexState::Stopped,
            version: None,
            volumes: vec![volume("scanning", 1, 2)],
            error: None,
        };
        assert_eq!(stopped.next_poll(), None, "only a running service is asked again");
    }
}
