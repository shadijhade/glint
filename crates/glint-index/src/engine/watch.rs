//! A thread that waits in a drive's change journal and signals the index's thread when it has news.

use super::stop::{StopShared, Woken, disk_bit, poke_bit};
use crate::volume;
use std::io;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Blocking wait on a drive's change journal.
pub(super) trait JournalWait: Send + Sync + 'static {
    /// Blocks until the journal has a record at or after `start`, or an error ends the wait.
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
    /// Where to wait from, as the journal position and id, until the thread picks it up.
    arm: Option<(i64, u64)>,
    quit: bool,
    exited: bool,
    /// The wait failed. The index's own read of the journal reports the cause.
    failed: bool,
}

struct WatchInner {
    source: Box<dyn JournalWait>,
    state: Mutex<WatchState>,
    cv: Condvar,
}

/// How `Watch::wait` ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Idle {
    Stopped,
    /// The journal has news, or something is wrong with it. Reading it reports which.
    Changed,
    /// An app wants to know what the drive's files take up (disk.rs).
    Asked,
    TimedOut,
    /// The watcher can't go on: poll instead.
    Failed,
}

/// A thread blocked in a read of the drive's change journal that pokes the index's thread when the journal has
/// news. Changes show at once and an idle drive causes no wakeups.
pub(super) struct Watch {
    inner: Arc<WatchInner>,
    stop: Arc<StopShared>,
    /// The bit this watcher pokes, and the one an app's question does.
    bit: u64,
    asked: u64,
    /// The thread is waiting, or about to, from the position it was given.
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
            asked: disk_bit(letter),
            armed: false,
            thread: Some(thread),
        })
    }

    /// Waits until the journal has a record past `cursor`, an app asks for what the drive's files take up, the service
    /// stops, or `time` passes.
    pub(super) fn wait(&mut self, cursor: i64, journal: u64, time: Duration) -> Idle {
        if !self.armed {
            self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).arm = Some((cursor, journal));
            self.inner.cv.notify_all();
            self.armed = true;
        }
        match self.stop.wait_poke(self.bit | self.asked, time) {
            Woken::Stopped => Idle::Stopped,
            Woken::TimedOut => Idle::TimedOut,
            // The thread still waits in the journal.
            Woken::Poked(bits) if bits & self.bit == 0 => Idle::Asked,
            Woken::Poked(_) => {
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

/// How long stopping a watcher keeps cancelling its read before leaving the thread to end with the process.
/// Stopping the service, and so updating it, must never hang on a driver that won't release a read.
const WATCH_STOP_PATIENCE: Duration = Duration::from_secs(2);

impl Drop for Watch {
    fn drop(&mut self) {
        let mut state = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.quit = true;
        // A cancel issued before the thread begins its read is lost, so repeat it until the thread ends.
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
            // A thread still in its read is left to end with the process rather than joined forever.
            if exited {
                let _ = thread.join();
            }
        }
    }
}
