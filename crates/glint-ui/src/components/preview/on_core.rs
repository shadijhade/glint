//! Work the previews run on glint-core's runtime, and why such work gave no answer.

use glint_core::host::async_runtime::{self, JoinError};
use std::future::Future;

/// A task on glint-core's runtime that panicked or was stopped before it answered.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct TaskError(#[from] JoinError);

/// Runs `future` on glint-core's runtime. It starts at once, not when awaited.
///
/// # Errors
///
/// When the task panicked or was stopped before it answered.
pub fn run<T: Send + 'static>(
    future: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = Result<T, TaskError>> + 'static {
    let running = async_runtime::spawn(future);
    async move { running.await.map_err(TaskError) }
}

/// [`run`] for a future that can fail itself.
///
/// # Errors
///
/// The future's own error, or [`TaskError`] when it gave no answer, either one as `F`.
pub fn try_run<T, E, F>(
    future: impl Future<Output = Result<T, E>> + Send + 'static,
) -> impl Future<Output = Result<T, F>> + 'static
where
    T: Send + 'static,
    E: Send + 'static,
    F: From<TaskError> + From<E>,
{
    let running = run(future);
    async move { Ok(running.await??) }
}
