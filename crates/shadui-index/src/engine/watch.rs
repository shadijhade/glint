//! A thread that waits in a drive's change journal and tells the index's thread when there is something new.

use super::stop::{StopShared, Woken, poke_bit};
use crate::volume;
use std::io;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// What a drive's change journal can be waited on with.
pub(super) trait JournalWait: Send + Sync + 'static {
    /// Blocks until the journal has a record at or after `start` (an error ends the wait too).
    ///
    /// # Errors
    ///
    /// When the journal can't be read: it went away, its records at `start` were deleted, the volume left, or the
    /// wait was cancelled.
    fn wait(&self, start: i64, id: u64) -> io::Result<()>;
    /// Ends a wait in progress on another thread.
    fn cancel(&self);
}

impl JournalWait for volume::Waiter {
    fn wait(&self, start: i64, id: u64) -> io::Result<()> {
        let mut buf = [0u8; 16 << 10];
        volume::Waiter::wait(self, start, id, &mut buf).map(drop)
    }

    fn cancel(&self) {
        volume::Waiter::cancel(self);
    }
}

#[derive(Default)]
struct WatchState {
    /// Where to wait from (the journal's position and id), until the thread takes it up.
    arm: Option<(i64, u64)>,
    quit: bool,
    exited: bool,
    /// The wait ended with an error: the journal, or the drive, has a problem the index's own read will name.
    failed: bool,
}

struct WatchInner {
    source: Box<dyn JournalWait>,
    state: Mutex<WatchState>,
    cv: Condvar,
}

/// What `Watch::wait` ended with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Idle {
    Stopped,
    /// The journal has something new (or something's wrong with it: reading it will say).
    Changed,
    TimedOut,
    /// The watcher can't go on: poll instead.
    Failed,
}

/// A thread that sits in a blocking read of the drive's change journal and pokes the index's thread when
/// the journal has something new, so a change shows at once and an idle drive costs no wakeups.
pub(super) struct Watch {
    inner: Arc<WatchInner>,
    stop: Arc<StopShared>,
    bit: u32,
    /// The thread is waiting (or about to) from the position it was given.
    armed: bool,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    pub(super) fn start(source: Box<dyn JournalWait>, stop: Arc<StopShared>, letter: char) -> Option<Watch> {
        let bit = poke_bit(letter);
        if bit == 0 {
            return None;
        }
        stop.clear_poke(bit);
        let inner = Arc::new(WatchInner {
            source,
            state: Mutex::default(),
            cv: Condvar::new(),
        });
        let (shared, poke) = (inner.clone(), stop.clone());
        let thread = thread::Builder::new()
            .name(format!("journal-watch-{letter}"))
            .spawn(move || {
                loop {
                    let (start, id) = {
                        let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
                        while state.arm.is_none() && !state.quit {
                            state = shared.cv.wait(state).unwrap_or_else(PoisonError::into_inner);
                        }
                        match state.arm.take() {
                            Some(arm) if !state.quit => arm,
                            _ => break,
                        }
                    };
                    let result = shared.source.wait(start, id);
                    let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
                    if state.quit {
                        break;
                    }
                    state.failed = result.is_err();
                    drop(state);
                    poke.poke(bit);
                }
                shared.state.lock().unwrap_or_else(PoisonError::into_inner).exited = true;
                shared.cv.notify_all();
            })
            .ok()?;
        Some(Watch {
            inner,
            stop,
            bit,
            armed: false,
            thread: Some(thread),
        })
    }

    /// Waits for the journal to have something past `cursor`, for the stop, or for `time` to pass.
    pub(super) fn wait(&mut self, cursor: i64, journal: u64, time: Duration) -> Idle {
        if !self.armed {
            self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).arm = Some((cursor, journal));
            self.inner.cv.notify_all();
            self.armed = true;
        }
        match self.stop.wait_poke(self.bit, time) {
            Woken::Stopped => Idle::Stopped,
            Woken::TimedOut => Idle::TimedOut,
            Woken::Poked => {
                self.armed = false;
                if self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).failed {
                    Idle::Failed
                } else {
                    Idle::Changed
                }
            }
        }
    }
}

/// How long stopping a drive's watcher keeps cancelling its read before leaving the thread to end with the
/// process: the service's stop, and so its updates, must never hang on a driver that won't let a read go.
const WATCH_STOP_PATIENCE: Duration = Duration::from_secs(2);

impl Drop for Watch {
    fn drop(&mut self) {
        let mut state = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.quit = true;
        // A cancel that comes before the thread has begun its read is lost: repeat it until the thread is gone.
        let started = Instant::now();
        while !state.exited && started.elapsed() < WATCH_STOP_PATIENCE {
            drop(state);
            self.inner.source.cancel();
            self.inner.cv.notify_all();
            state = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
            if !state.exited {
                state = self
                    .inner
                    .cv
                    .wait_timeout(state, Duration::from_millis(5))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
        }
        let exited = state.exited;
        drop(state);
        if let Some(thread) = self.thread.take() {
            // A thread still in its read is left behind (it ends with the process) rather than joined forever.
            if exited {
                let _ = thread.join();
            }
        }
    }
}
