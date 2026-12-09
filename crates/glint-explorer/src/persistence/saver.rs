//! The worker thread that writes the state: debounced, atomic, never on the app's thread.

use super::error::SaveError;
use super::file::save_to;
use glint_model::store::AppState;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// How long after the last change the state is written.
pub(super) const DEBOUNCE: Duration = Duration::from_millis(500);

/// A state that keeps changing is written at least this often.
const MAX_WAIT: Duration = Duration::from_secs(5);

/// How long quitting waits for the last write.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(3);

enum Message {
    /// The app's state changed: once things settle the worker asks for it (`Saver::start_asking`).
    Changed,
    /// The state the worker asked for: written now.
    Write(Box<AppState>),
    /// Write now (this state), then say so.
    Flush(Box<AppState>, Sender<()>),
}

/// What the worker tells the app, on the channel [`Saver::start_asking`] returns.
#[derive(Debug)]
pub enum Said {
    /// Things have settled: hand the state over ([`Saver::write`]).
    Ask,
    /// The state couldn't be written, with why. Said once, and again only after a write that worked.
    Failed(SaveError),
}

/// How long the worker waits for the state it asked for before asking again (and keeping the change in mind).
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// Writes the state on a worker thread: debounced, atomic, never on the caller's thread. Cheap to clone.
#[derive(Clone)]
pub struct Saver {
    to_worker: Sender<Message>,
}

impl Saver {
    /// Starts the worker for `path`. The app says only that its state changed ([`Saver::changed`]): once things
    /// settle, the worker asks for the state on the returned channel, and the app hands it over ([`Saver::write`]).
    /// The state is copied once per save, not once per change: a folder opened changed it (and copied all of it,
    /// the visits, the folders' views, the session) every time. The worker ends when every `Saver` is dropped.
    ///
    /// The worker holds only a weak end of the channel: the strong one (returned) is the app's to keep and drop
    /// on its own thread, so the channel is never closed by the worker as it ends (which would wake the task
    /// waiting on it from the wrong thread).
    #[must_use]
    pub fn start_asking(path: PathBuf) -> (Saver, async_channel::Sender<Said>, async_channel::Receiver<Said>) {
        let (asks, asked) = async_channel::bounded(1);
        (Self::start_with(path, asks.downgrade()), asks, asked)
    }

    fn start_with(path: PathBuf, asks: async_channel::WeakSender<Said>) -> Saver {
        let (to_worker, inbox) = mpsc::channel::<Message>();
        let spawned = std::thread::Builder::new().name("glint-persist".into()).spawn(move || {
            // Whether the app was told that writing fails: it hears of it once, not at every change while it lasts.
            let told = std::cell::Cell::new(false);
            let write = |state: &AppState| match save_to(&path, state) {
                Ok(()) => told.set(false),
                // With the channel full (an ask the app hasn't taken yet), the next write that fails says it.
                Err(why) => {
                    if !told.get()
                        && asks
                            .upgrade()
                            .is_some_and(|asks| asks.try_send(Said::Failed(why)).is_ok())
                    {
                        told.set(true);
                    }
                }
            };
            // Changes the app hasn't handed over yet; when the app was asked for its state (and not answered yet);
            // and when the wait for things to settle began.
            let mut changed = false;
            let mut asked: Option<Instant> = None;
            let mut first_pending_at = Instant::now();
            // Asks the app for its state: the changes are its to hand over now. Without anyone to ask, forgotten.
            let ask = |changed: &mut bool, asked: &mut Option<Instant>| {
                let sent = asks.upgrade().is_some_and(|asks| {
                    matches!(
                        asks.try_send(Said::Ask),
                        Ok(()) | Err(async_channel::TrySendError::Full(_))
                    )
                });
                *asked = sent.then(Instant::now);
                *changed = false;
            };
            loop {
                let settling = changed && asked.is_none();
                let received = if settling {
                    let wait = DEBOUNCE.min(MAX_WAIT.saturating_sub(first_pending_at.elapsed()));
                    inbox.recv_timeout(wait)
                } else if let Some(at) = asked {
                    inbox.recv_timeout(ASK_AGAIN.saturating_sub(at.elapsed()))
                } else {
                    inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match received {
                    Err(RecvTimeoutError::Timeout) => {
                        if changed && asked.is_none() {
                            ask(&mut changed, &mut asked);
                        } else if asked.is_some_and(|at| at.elapsed() >= ASK_AGAIN) {
                            // No answer: what was asked for is still to write.
                            ask(&mut changed, &mut asked);
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Message::Changed) => {
                        if !settling && asked.is_none() {
                            first_pending_at = Instant::now();
                        }
                        changed = true;
                        if asked.is_none() && first_pending_at.elapsed() >= MAX_WAIT {
                            ask(&mut changed, &mut asked);
                        }
                    }
                    Ok(Message::Write(state)) => {
                        write(&state);
                        asked = None;
                        // Changes since the app was asked: their own wait for quiet.
                        if changed {
                            first_pending_at = Instant::now();
                        }
                    }
                    Ok(Message::Flush(state, done)) => {
                        changed = false;
                        write(&state);
                        let _ = done.send(());
                    }
                }
            }
        });
        if let Err(e) = spawned {
            glint_core::crash::note(format_args!("couldn't start the saving thread: {e}"));
        }
        Saver { to_worker }
    }

    /// The app's state changed: it's asked for once things settle (see [`Saver::start_asking`]).
    pub fn changed(&self) {
        let _ = self.to_worker.send(Message::Changed);
    }

    /// The state the worker asked for.
    pub fn write(&self, state: AppState) {
        let _ = self.to_worker.send(Message::Write(Box::new(state)));
    }

    /// Writes `state` now and waits (a few seconds at most) until it is on disk. For quitting, and from a
    /// background thread: it blocks.
    pub fn flush(&self, state: AppState) {
        let (done, wait) = mpsc::channel();
        if self.to_worker.send(Message::Flush(Box::new(state), done)).is_ok()
            && wait.recv_timeout(FLUSH_TIMEOUT).is_err()
        {
            glint_core::crash::note(format_args!("the state wasn't written before quitting"));
        }
    }
}
