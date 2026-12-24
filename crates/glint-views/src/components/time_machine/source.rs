//! What the scrubber asks of the PC: the stops of a folder, what changed at one, restoring and staging an entry.

use super::{App, Arc, Future, Moment, Pin, Result, TimeEntry, core_bridge};
use glint_core::host;
use glint_core::time_machine::{self, Staged};
use std::ops::ControlFlow;

/// Why the stops of a folder weren't read, or an entry wasn't compared, restored or staged.
#[derive(Debug, thiserror::Error)]
pub enum TimeError {
    /// Windows' restore dialog belongs to a window, and Glint had none yet.
    #[error("{}", crate::t!("Glint's window isn't open"))]
    NoWindow,
    #[error(transparent)]
    Core(#[from] time_machine::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] host::async_runtime::JoinError),
}

/// Boxed future used by [`Source`].
pub(super) type Fut<T> = Pin<Box<dyn Future<Output = T> + Send>>;
/// Receives a batch of stops as soon as one source has them (any thread), and answers whether anyone still listens:
/// `Break` once nobody does, so the sources stop.
pub type MomentsSink = Arc<dyn Fn(Vec<Moment>) -> ControlFlow<()> + Send + Sync>;
/// Asks every source for the stops of a folder, giving each batch to the sink; done when all have answered.
pub(super) type MomentsFn = Arc<dyn Fn(String, MomentsSink) -> Fut<Result<(), TimeError>> + Send + Sync>;
pub(super) type InspectFn = Arc<dyn Fn(String, Moment) -> Fut<Result<Vec<TimeEntry>, TimeError>> + Send + Sync>;
pub(super) type RestoreFn = Arc<dyn Fn(String, TimeEntry) -> Fut<Result<String, TimeError>> + Send + Sync>;
pub(super) type StageFn = Arc<dyn Fn(TimeEntry) -> Fut<Result<Staged, TimeError>> + Send + Sync>;

/// Backend data source for [`super::TimeMachineModel`]: `glint-core` in production, a fake in tests.
#[derive(Clone)]
pub struct Source {
    /// Streams the historical moments available for a folder, batch by batch.
    pub moments: MomentsFn,
    /// Diffs `folder` at `moment` against today's live folder.
    pub inspect: InspectFn,
    /// Restores a single entry into `folder`.
    pub restore: RestoreFn,
    /// Stages a historical file version to a temp file for diffing against today.
    pub stage: StageFn,
}

impl Source {
    /// Real implementation backed by `glint-core`.
    pub fn core(cx: &App) -> Self {
        let win = core_bridge::main_window(cx);
        Source {
            moments: Arc::new(|folder, sink| {
                Box::pin(
                    async move { Ok(host::async_runtime::spawn(time_machine::stream_moments(folder, sink)).await??) },
                )
            }),
            inspect: Arc::new(|folder, moment| {
                Box::pin(async move {
                    Ok(host::async_runtime::spawn(time_machine::inspect_moment(folder.into(), moment)).await??)
                })
            }),
            restore: Arc::new(move |folder, item| {
                let win = win.clone();
                Box::pin(async move {
                    let window = win.ok_or(TimeError::NoWindow)?;
                    Ok(host::async_runtime::spawn(time_machine::restore_item(window, folder, item)).await??)
                })
            }),
            stage: Arc::new(|item| {
                Box::pin(async move { Ok(host::async_runtime::spawn(time_machine::stage_item(item)).await??) })
            }),
        }
    }

    /// Finds nothing: the tests have no core.
    #[cfg(test)]
    pub(crate) fn none() -> Self {
        Source {
            moments: Arc::new(|_, _| Box::pin(async { Ok(()) })),
            inspect: Arc::new(|_, _| Box::pin(async { Ok(Vec::new()) })),
            restore: Arc::new(|_, _| Box::pin(async { Err(TimeError::NoWindow) })),
            stage: Arc::new(|_| Box::pin(async { Err(TimeError::NoWindow) })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_failure_keeps_core_words_and_a_missing_window_says_so() {
        let gone = TimeError::from(time_machine::Error::NotAFile);
        assert_eq!(gone.to_string(), time_machine::Error::NotAFile.to_string());
        assert_eq!(TimeError::NoWindow.to_string(), "Glint's window isn't open");
    }
}
