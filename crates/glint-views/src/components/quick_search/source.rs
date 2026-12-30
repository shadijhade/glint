//! Where Quick Search's answers come from: glint-core in the app, a fake in tests.
//!
//! The view asks a [`Source`] and never calls core itself, so tests inject a fake and nothing touches the PC.
//!
//! [`Source::find`] starts core's `find_files` and hands back a stream of [`Found`]: who is
//! answering, the best [`LIMIT`](super::search::LIMIT) results so far (ranked), an error, and the end. Core's
//! channel delivers JSON and byte buffers from its own search thread; they are decoded and ranked there
//! ([`CoreSource`]'s channel callback), so the UI thread only ever receives ready results.

use super::search::{ASKED, Collector, LANE};
use crate::core_bridge;
use crate::platform::dragdrop::{self, DragEnd, DragError, Offer};
use glint_core::host::Manager as _;
use glint_core::host::async_runtime::JoinError;
use glint_core::host::ipc::Channel;
use glint_model::entries::FileEntry;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};

/// A future that needn't be `Send`: the view awaits it on the UI thread.
pub type Fut<T> = Pin<Box<dyn Future<Output = T>>>;

/// Why [`Source`] couldn't do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// Core hasn't made its search state yet.
    #[error("Glint's search isn't ready yet")]
    NotReady,
    /// The window core hands dialogs to isn't there.
    #[error("Quick Search has no window to open it from")]
    NoWindow,
    /// The task that made the call panicked or was dropped.
    #[error(transparent)]
    Lost(#[from] JoinError),
    /// Core refused, with its reason (a bad filter, a file that won't open).
    #[error("{0}")]
    Refused(String),
}

/// What a search is told besides its words (the settings it follows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Include hidden and system files (Settings → Show hidden).
    pub hidden: bool,
    /// Names or globs to skip (Settings → Find exclusions).
    pub exclude: Vec<String>,
}

/// One thing a running search says.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// Who answers.
    Started { engine: glint_core::find::Engine },
    /// The best results so far, best first. Each replaces the last.
    Results(Vec<FileEntry>),
    /// The search failed (fd couldn't start, the index stopped answering…). What it found before stays found, and it
    /// failed even when its end follows.
    Error(String),
    /// The search ended. `count` is all it found, not just what is shown; `fuzzy` says these are close matches.
    Finished {
        count: usize,
        elapsed: f64,
        limited: bool,
        fuzzy: bool,
    },
}

/// What Quick Search asks of the rest of Glint.
pub trait Source {
    /// The roots to search: every fixed and removable drive (`searchable`). Empty if Windows can't say.
    fn drives(&self) -> Fut<Vec<String>>;

    /// Starts a search of `roots` for `query`. The stream ends when the search does. An `Err` is a query core
    /// refuses (a bad filter): the search failed before it began. A newer `find` ends the older one.
    fn find(
        &self,
        roots: Vec<String>,
        query: String,
        options: Options,
    ) -> Fut<Result<async_channel::Receiver<Found>, SourceError>>;

    /// Ends the search in flight, if there is one.
    fn cancel(&self);

    /// What the keys type on each of the person's keyboards, asked for when the index finds nothing.
    fn keyboards(&self) -> Vec<Vec<String>>;

    /// Opens a file with its app, a program, a folder in File Explorer's way: `Some(folder)` when the item was a
    /// shortcut to a folder, for Glint to open.
    fn open(&self, path: PathBuf) -> Fut<Result<Option<PathBuf>, SourceError>>;

    /// Whether Quick Search was summoned over an Open or Save As dialog (`quick_dialog`).
    fn over_dialog(&self) -> bool;

    /// Puts that dialog in `folder`: false when there was none or it has gone (`quick_jump`). An `Err` is a dialog
    /// that didn't take the folder.
    fn jump(&self, folder: String) -> Fut<Result<bool, SourceError>>;

    /// Drags `paths` out into another app (Explorer, a mail…) once the pointer has moved far enough. Resolves to
    /// how the drag ended.
    fn drag(&self, cx: &gpui_kit::App, paths: Vec<PathBuf>) -> Fut<Result<DragEnd, DragError>>;
}

/// What core's search said, as a [`Found`]. `collector` ranks the results so far.
fn found_from(event: glint_core::find::FindEvent, collector: &Mutex<Collector>) -> Found {
    use glint_core::find::FindEvent;
    match event {
        FindEvent::Started { engine } => Found::Started { engine },
        FindEvent::Found(entries) => {
            let rows: Vec<FileEntry> = entries
                .into_iter()
                .map(|entry| core_bridge::file_entry(entry, "", None))
                .collect();
            let mut collector = collector.lock().unwrap_or_else(PoisonError::into_inner);
            Found::Results(collector.add(rows))
        }
        // Quick search never asks for marks, so this doesn't come; if it did, the ranking so far stands.
        FindEvent::Marked(_) => {
            Found::Results(collector.lock().unwrap_or_else(PoisonError::into_inner).add(Vec::new()))
        }
        // Worded as it comes: the outcome line shows it at once.
        FindEvent::Error(error) => Found::Error(error.to_string()),
        FindEvent::Finished {
            count,
            elapsed,
            limited,
            fuzzy,
        } => Found::Finished {
            count,
            elapsed,
            limited,
            fuzzy,
        },
    }
}

/// glint-core, as a [`Source`].
pub struct CoreSource {
    app: glint_core::host::AppHandle,
}

impl CoreSource {
    /// A source for `app` (`core_bridge`'s `Core::app`).
    #[must_use]
    pub fn new(app: glint_core::host::AppHandle) -> Self {
        Self { app }
    }
}

impl Source for CoreSource {
    fn drives(&self) -> Fut<Vec<String>> {
        let running = glint_core::host::async_runtime::spawn(glint_core::fsx::list_drives(|_| {}));
        Box::pin(async move {
            let drives = running.await.ok().and_then(Result::ok).unwrap_or_default();
            drives
                .into_iter()
                .filter(|drive| {
                    matches!(
                        drive.kind,
                        glint_core::fsx::DriveKind::Fixed | glint_core::fsx::DriveKind::Removable
                    )
                })
                .map(|drive| drive.path)
                .collect()
        })
    }

    fn find(
        &self,
        roots: Vec<String>,
        query: String,
        options: Options,
    ) -> Fut<Result<async_channel::Receiver<Found>, SourceError>> {
        let (sender, receiver) = async_channel::unbounded::<Found>();
        let collector = Mutex::new(Collector::new(&query));
        // Runs on core's search thread, so making rows and ranking never touch the UI thread.
        let channel = Channel::new(move |event| {
            sender
                .try_send(found_from(event, &collector))
                .map_err(|_| glint_core::host::Error::Gone)
        });
        let app = self.app.clone();
        let running = glint_core::host::async_runtime::spawn(async move {
            let state = app.try_state::<glint_core::AppState>().ok_or(SourceError::NotReady)?;
            let options = glint_core::find::FindOptions {
                hidden: options.hidden,
                respect_ignore: false,
                exclude: options.exclude,
                max_results: Some(ASKED),
                index: glint_core::find::IndexOptions {
                    fuzzy: true,
                    rank: true,
                    marks: false,
                },
            };
            glint_core::find::find_files(&state, roots, query, options, channel, LANE.to_string())
                .map_err(|e| SourceError::Refused(e.to_string()))
        });
        Box::pin(async move {
            running.await??;
            Ok(receiver)
        })
    }

    fn cancel(&self) {
        let app = self.app.clone();
        // Ending a search kills fd's process: not on the UI thread.
        glint_core::host::async_runtime::spawn_blocking(move || {
            if let Some(state) = app.try_state::<glint_core::AppState>() {
                glint_core::find::cancel_find(&state, LANE);
            }
        });
    }

    fn keyboards(&self) -> Vec<Vec<String>> {
        glint_win::input::keyboards()
    }

    fn open(&self, path: PathBuf) -> Fut<Result<Option<PathBuf>, SourceError>> {
        let Some(window) = self.app.window(super::window::LABEL) else {
            return Box::pin(async { Err(SourceError::NoWindow) });
        };
        let running = glint_core::host::async_runtime::spawn(glint_core::shell::open_item(window, path));
        Box::pin(async move { running.await?.map_err(|e| SourceError::Refused(e.to_string())) })
    }

    fn over_dialog(&self) -> bool {
        glint_core::dialogs::quick_dialog()
    }

    fn jump(&self, folder: String) -> Fut<Result<bool, SourceError>> {
        // It talks to another app's window, which may be slow to answer: a blocking thread.
        let running = glint_core::host::async_runtime::spawn_blocking(move || glint_core::dialogs::quick_jump(&folder));
        Box::pin(async move { running.await?.map_err(|e| SourceError::Refused(e.to_string())) })
    }

    fn drag(&self, cx: &gpui_kit::App, paths: Vec<PathBuf>) -> Fut<Result<DragEnd, DragError>> {
        Box::pin(dragdrop::start_drag_out(cx, super::window::LABEL, paths, Offer::Any))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::find::FindEvent;

    #[test]
    fn core_events_become_found_items() {
        let collector = Mutex::new(Collector::new("a"));
        assert_eq!(
            found_from(
                FindEvent::Started {
                    engine: glint_core::find::Engine::IndexAndFd
                },
                &collector
            ),
            Found::Started {
                engine: glint_core::find::Engine::IndexAndFd
            }
        );
        assert_eq!(
            found_from(
                FindEvent::Error(glint_core::find::Error::Fd("no such folder".into())),
                &collector
            ),
            Found::Error("no such folder".into())
        );
        assert_eq!(
            found_from(
                FindEvent::Finished {
                    count: 7,
                    elapsed: 12.5,
                    limited: true,
                    fuzzy: false
                },
                &collector
            ),
            Found::Finished {
                count: 7,
                elapsed: 12.5,
                limited: true,
                fuzzy: false
            }
        );
    }

    #[test]
    fn results_are_ranked_as_they_arrive() {
        use glint_core::fsx::Entry;
        let entry = |path: &str| Entry {
            name: path.rsplit('\\').next().unwrap_or(path).into(),
            path: Some(path.into()),
            dir: false,
            size: 10,
            modified: 0,
            attrs: 0,
            on_disk: glint_model::entries::OnDisk::UNKNOWN,
        };
        let collector = Mutex::new(Collector::new("note"));
        let Found::Results(results) = found_from(FindEvent::Found(vec![entry(r"C:\z\my-note.txt")]), &collector) else {
            panic!("results give results");
        };
        assert_eq!(results.len(), 1);
        // The second batch brings a better name: both are held, the better first.
        let Found::Results(results) = found_from(FindEvent::Found(vec![entry(r"C:\z\note.txt")]), &collector) else {
            panic!("results give results");
        };
        let paths: Vec<_> = results.iter().map(|e| e.path.to_str().unwrap()).collect();
        assert_eq!(paths, [r"C:\z\note.txt", r"C:\z\my-note.txt"]);
    }
}
