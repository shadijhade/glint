//! What the scrubber asks of the PC: the stops of a folder, what changed at one, restoring and staging an entry.

use super::{App, Arc, Future, Moment, PathBuf, Pin, Result, TimeEntry, core_bridge};
use glint_core::host::Manager as _;

/// Boxed future used by [`Source`].
pub type Fut<T> = Pin<Box<dyn Future<Output = T> + Send>>;
/// Receives a batch of stops as soon as one source has them (any thread).
pub type MomentsSink = Arc<dyn Fn(Vec<Moment>) + Send + Sync>;
/// Asks every source for the stops of a folder, giving each batch to the sink; done when all have answered.
pub type MomentsFn = Arc<dyn Fn(String, MomentsSink) -> Fut<Result<(), String>> + Send + Sync>;
pub type InspectFn = Arc<dyn Fn(String, Moment) -> Fut<Result<Vec<TimeEntry>, String>> + Send + Sync>;
pub type RestoreFn = Arc<dyn Fn(String, TimeEntry) -> Fut<Result<String, String>> + Send + Sync>;
pub type StageFn = Arc<dyn Fn(TimeEntry) -> Fut<Result<PathBuf, String>> + Send + Sync>;

/// Backend data source for [`TimeMachineModel`]: `glint-core` in production, a fake in tests.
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
        let win = cx.try_global::<core_bridge::Core>().and_then(|core| {
            core.app
                .window(crate::workspace::MAIN)
                .or_else(|| core.app.windows().into_values().next())
        });
        Source {
            moments: Arc::new(|folder, sink| {
                Box::pin(async move {
                    core_bridge::run(glint_core::time_machine::stream_moments(folder, sink))
                        .await
                        .and_then(|r| r.map_err(|e| e.to_string()))
                })
            }),
            inspect: Arc::new(|folder, moment| {
                Box::pin(async move {
                    core_bridge::run(glint_core::time_machine::inspect_moment(folder.into(), moment))
                        .await
                        .and_then(|r| r.map_err(|e| e.to_string()))
                })
            }),
            restore: Arc::new(move |folder, item| {
                let win = win.clone();
                Box::pin(async move {
                    let window = win.ok_or_else(|| "Main window handle unavailable".to_string())?;
                    core_bridge::run(glint_core::time_machine::restore_item(window, folder, item))
                        .await
                        .and_then(|r| r.map_err(|e| e.to_string()))
                })
            }),
            stage: Arc::new(|item| {
                Box::pin(async move {
                    core_bridge::run(glint_core::time_machine::stage_item(item))
                        .await
                        .and_then(|r| r.map_err(|e| e.to_string()))
                })
            }),
        }
    }
}
