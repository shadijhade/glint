//! What the head asks core off the UI thread: marks in a folder, marks beside the files, and history.

use crate::kit::prelude::*;
use glint_core::marks::MarkedIn;
use glint_model::location::Location;
use glint_model::marks::Marks;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Why a question to core about a folder got no answer.
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    /// A task on core's runtime panicked or was cancelled.
    #[error(transparent)]
    Join(#[from] glint_core::host::async_runtime::JoinError),
    /// Moving the marks into the files failed.
    #[error(transparent)]
    Beside(#[from] glint_core::marks::beside::Error),
}

/// Runs one of core's questions off the UI thread.
///
/// # Errors
///
/// When the task that waits for core fails, or the question does.
async fn through_core<T: Send + 'static, E: Into<ProbeError> + Send + 'static>(
    question: impl Future<Output = Result<T, E>> + Send + 'static,
) -> Result<T, ProbeError> {
    glint_core::host::async_runtime::spawn(question)
        .await?
        .map_err(Into::into)
}

/// A question to core about a folder, answered off the UI thread.
pub(super) type Call<T> =
    Arc<dyn Fn(Location) -> Pin<Box<dyn Future<Output = Result<T, ProbeError>> + Send>> + Send + Sync>;

/// How the head finds out what its smart buttons need to know off the UI thread. A test puts its own answers here.
#[derive(Clone)]
pub struct Probes {
    /// The marked items right inside a folder, from the index's memory; None where the index doesn't know it.
    pub marks_in: Call<Option<Vec<MarkedIn>>>,
    /// The marks of a folder itself.
    pub own: Call<Marks>,
    /// How many items of a folder have their marks beside them.
    pub beside: Call<u64>,
    /// Moves the marks beside the files of a folder into the files; how many moved.
    pub move_in: Call<u64>,
    /// Whether Time Machine would have something to scrub in this folder.
    pub history: Arc<dyn Fn(Location) -> bool + Send + Sync>,
}

impl Probes {
    /// What `glint-core` answers. It takes each folder as text.
    #[must_use]
    pub fn core() -> Self {
        use glint_core::marks;
        Probes {
            marks_in: Arc::new(|folder| Box::pin(through_core(marks::marks_in(folder.text().into_owned())))),
            own: Arc::new(|folder| {
                let read = marks::marks_read(vec![folder.text().into_owned()]);
                Box::pin(through_core(async {
                    read.await.map(|mut read| read.pop().unwrap_or_default())
                }))
            }),
            beside: Arc::new(|folder| Box::pin(through_core(marks::marks_beside(folder.text().into_owned())))),
            move_in: Arc::new(|folder| Box::pin(through_core(marks::marks_move_in(folder.text().into_owned())))),
            history: Arc::new(|folder| glint_core::lens::has_history(&folder.text())),
        }
    }

    /// Answers that need no core: the index knows the folder, nothing in it is marked nor is it, nothing is beside.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn quiet() -> Self {
        Probes {
            marks_in: Arc::new(|_| Box::pin(async { Ok(Some(Vec::new())) })),
            own: Arc::new(|_| Box::pin(async { Ok(Marks::default()) })),
            beside: Arc::new(|_| Box::pin(async { Ok(0) })),
            move_in: Arc::new(|_| Box::pin(async { Ok(0) })),
            history: Arc::new(|_| false),
        }
    }
}
