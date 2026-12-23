//! The worker thread that writes the state: debounced, atomic, never on the app's thread.

use super::error::SaveError;
use super::file::StateFile;
use crate::unheard::{Unheard, unheard};
use glint_model::store::AppState;
use std::sync::Arc;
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

impl Message {
    /// The state it carries, if it carries one.
    fn into_state(self) -> Option<Box<AppState>> {
        match self {
            Message::Changed => None,
            Message::Write(state) | Message::Flush(state, _) => Some(state),
        }
    }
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
///
/// Without the worker, whose thread couldn't start (which the app is told) or ended, nothing is written as things
/// change: [`Saver::flush`] writes the state on its own caller's thread.
#[derive(Clone)]
pub struct Saver {
    to_worker: Sender<Message>,
    /// The state's file, for [`Saver::flush`] to write without the worker.
    file: Arc<StateFile>,
}

impl Saver {
    /// Starts the worker for `file`. The app says only that its state changed ([`Saver::changed`]): once things
    /// settle, the worker asks for the state on the returned channel, and the app hands it over ([`Saver::write`]).
    /// The state is copied once per save, not once per change: a folder opened changed it (and copied all of it,
    /// the visits, the folders' views, the session) every time. The worker ends when every `Saver` is dropped.
    ///
    /// The worker holds only a weak end of the channel: the strong one (returned) is the app's to keep and drop
    /// on its own thread, so the channel is never closed by the worker as it ends (which would wake the task
    /// waiting on it from the wrong thread).
    #[must_use]
    pub fn start_asking(
        file: impl Into<StateFile>,
    ) -> (Saver, async_channel::Sender<Said>, async_channel::Receiver<Said>) {
        let (asks, asked) = async_channel::bounded(1);
        (Self::start_with(file.into(), asks.downgrade()), asks, asked)
    }

    fn start_with(file: StateFile, asks: async_channel::WeakSender<Said>) -> Saver {
        Self::start_on(file, asks, |work| {
            std::thread::Builder::new()
                .name("glint-persist".into())
                .spawn(work)
                .map(drop)
        })
    }

    /// [`Saver::start_with`], with the worker started by `spawn` (tests hand it one that fails). When the worker can't
    /// start, the app is told on `asks`, as it is of a write that failed.
    pub(super) fn start_on(
        file: impl Into<StateFile>,
        asks: async_channel::WeakSender<Said>,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
    ) -> Saver {
        let file = Arc::new(file.into());
        let (to_worker, inbox) = mpsc::channel::<Message>();
        let target = file.clone();
        let tell = asks.clone();
        let spawned = spawn(Box::new(move || {
            // Whether the app was told that writing fails: it hears of it once, not at every change while it lasts.
            let told = std::cell::Cell::new(false);
            let write = |state: &AppState| match target.save(state) {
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
                        // A flush that stopped waiting has noted it.
                        unheard(done.send(()), Unheard::Left);
                    }
                }
            }
        }));
        if let Err(e) = spawned {
            // Said once, as a write that failed is; the channel is new, so it has room. The app notes what it is told
            // in the crash log, so it is noted here only when nobody hears it.
            match tell.upgrade() {
                Some(asks) => unheard(asks.try_send(Said::Failed(SaveError::NoWorker(e))), Unheard::Left),
                None => glint_core::crash::note(format_args!("couldn't start the saving thread: {e}")),
            }
        }
        Saver { to_worker, file }
    }

    /// The app's state changed: it's asked for once things settle (see [`Saver::start_asking`]).
    pub fn changed(&self) {
        unheard(self.to_worker.send(Message::Changed), Unheard::Covered);
    }

    /// The state the worker asked for.
    pub fn write(&self, state: AppState) {
        unheard(self.to_worker.send(Message::Write(Box::new(state))), Unheard::Covered);
    }

    /// Writes `state` now and waits (a few seconds at most) until it is on disk. For quitting, and from a
    /// background thread: it blocks. Without the worker it writes `state` itself.
    pub fn flush(&self, state: AppState) {
        let (done, wait) = mpsc::channel();
        match self.to_worker.send(Message::Flush(Box::new(state), done)) {
            Ok(()) => match wait.recv_timeout(FLUSH_TIMEOUT) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => {
                    glint_core::crash::note(format_args!("the state wasn't written before quitting"));
                }
                // It ended as it wrote, which only a panic does: that is in the crash log.
                Err(RecvTimeoutError::Disconnected) => {
                    glint_core::crash::note(format_args!("the saving thread ended before it wrote the state"));
                }
            },
            Err(mpsc::SendError(unsent)) => {
                if let Some(state) = unsent.into_state()
                    && let Err(e) = self.file.save(&state)
                {
                    glint_core::crash::note(format_args!("couldn't write the state: {e}"));
                }
            }
        }
    }
}
