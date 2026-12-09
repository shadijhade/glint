//! The pipe with a watchdog that cancels a read or write that waits too long for the service.

use crate::pipe::PipeIo;
use crate::win::{self, Handle};
use std::io::{self, Read, Write};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::ERROR_OPERATION_ABORTED;

/// How long one read from the service, or one write to it of up to `WRITE_STEP`, may wait before the app gives
/// up with `TimedOut`. Without a limit a hung service would hold the asking thread forever, plus one more thread
/// with each status poll. Answers take seconds at most, and a long answer arrives a frame at a time. Listing
/// shadow copies can take longer while VSS starts. After the app gives up, an administrator asks VSS directly
/// (`shadow::list`, which waits as long as VSS takes), and otherwise it finds them by device (`shadow::probe`).
pub(super) const STALL_LIMIT: Duration = Duration::from_secs(30);
/// The update hand-off's: before the service answers, it writes the new executable out, flushes it and starts it,
/// which an antivirus scanning the new file can hold up.
pub(super) const UPDATE_STALL_LIMIT: Duration = Duration::from_secs(120);
/// How soon the watchdog cancels an overdue call again, in case its thread hadn't entered the call yet.
const CANCEL_AGAIN: Duration = Duration::from_millis(100);
/// The most a write sends at once, so a long write, such as the update's executable, gets a deadline per step.
const WRITE_STEP: usize = 64 << 10;

/// The threads in an exchange with the service, and the deadline of the call each is in. The watchdog (`watch`,
/// a thread started with the first exchange) cancels a call past its deadline. An entry and the thread handle it
/// owns are removed only under the lock, so the watchdog never uses a closed handle. A deadline is set only while
/// its thread is in that call, so nothing else the thread does is cancelled.
struct Waits {
    entries: Vec<Wait>,
    last_id: u64,
    /// When the watchdog wakes next. `None` while there is no deadline to wait for.
    wake: Option<Instant>,
    watching: bool,
}

struct Wait {
    id: u64,
    thread: Handle,
    deadline: Option<Instant>,
    /// The deadline passed during the call, which was cancelled.
    expired: bool,
}

/// Process-wide, because one watchdog thread serves every thread's exchanges.
static WAITS: Mutex<Waits> = Mutex::new(Waits {
    entries: Vec::new(),
    last_id: 0,
    wake: None,
    watching: false,
});
/// Wakes the watchdog for a deadline sooner than the one it sleeps until. Process-wide, as `WAITS` is.
static WAITS_CHANGED: Condvar = Condvar::new();

#[cfg(test)]
thread_local! {
    /// The stall limit of this thread's exchanges, for a test: short, so that it takes a moment.
    pub(super) static TEST_LIMIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

fn lock_waits() -> MutexGuard<'static, Waits> {
    WAITS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The watchdog thread. It cancels each overdue call, repeating until the call's thread has left it, for as long as
/// the process runs.
fn watch() -> ! {
    let mut waits = lock_waits();
    loop {
        let now = Instant::now();
        let mut wake: Option<Instant> = None;
        for entry in &mut waits.entries {
            let Some(deadline) = entry.deadline else {
                continue;
            };
            let next = if deadline <= now {
                entry.expired = true;
                // The handle stays open while its entry is listed, and the lock held here keeps it listed.
                win::cancel_synchronous_io(&entry.thread);
                now + CANCEL_AGAIN
            } else {
                deadline
            };
            wake = Some(wake.unwrap_or(next).min(next));
        }
        waits.wake = wake;
        waits = match wake {
            Some(at) => {
                WAITS_CHANGED
                    .wait_timeout(waits, at.saturating_duration_since(now))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => WAITS_CHANGED.wait(waits).unwrap_or_else(PoisonError::into_inner),
        };
    }
}

/// Sets the deadline of the entry `id`, or clears it with `None`. Returns whether its last call expired.
fn set_deadline(id: u64, deadline: Option<Instant>) -> bool {
    let mut waits = lock_waits();
    let mut expired = false;
    if let Some(entry) = waits.entries.iter_mut().find(|entry| entry.id == id) {
        expired = std::mem::replace(&mut entry.expired, false);
        entry.deadline = deadline;
    }
    // The watchdog sleeps until the earliest listed deadline, so a sooner one must wake it.
    if let Some(at) = deadline
        && waits.wake.is_none_or(|wake| at < wake)
    {
        WAITS_CHANGED.notify_one();
    }
    expired
}

/// A `PipeIo` that gives up on a service that stops answering. A read or write waiting longer than `limit` is
/// cancelled by the watchdog and fails with `TimedOut`. Each call has its own deadline, so an answer that keeps
/// arriving is never cut off however long it takes in all. It is used only on the thread that created it, whose
/// calls the watchdog cancels.
pub(super) struct Watched<'a> {
    io: PipeIo<'a>,
    limit: Duration,
    /// This thread's entry in `WAITS`. `None` without a watchdog or a handle to the thread, so there is no deadline.
    id: Option<u64>,
}

impl<'a> Watched<'a> {
    pub(super) fn new(pipe: &'a Handle, limit: Duration) -> Self {
        #[cfg(test)]
        let limit = TEST_LIMIT.get().unwrap_or(limit);
        let id = win::open_current_thread().ok().and_then(|thread| {
            let mut waits = lock_waits();
            if !waits.watching {
                let spawned = std::thread::Builder::new().name("index-watchdog".into()).spawn(watch);
                waits.watching = spawned.is_ok();
            }
            if !waits.watching {
                return None;
            }
            waits.last_id += 1;
            let id = waits.last_id;
            waits.entries.push(Wait {
                id,
                thread,
                deadline: None,
                expired: false,
            });
            Some(id)
        });
        Watched {
            io: PipeIo(pipe),
            limit,
            id,
        }
    }

    /// `call` on the pipe, with this thread's deadline set while it runs.
    ///
    /// # Errors
    ///
    /// `TimedOut` when the watchdog cancelled the call, and any other error of `call`.
    fn call<T>(&mut self, call: impl FnOnce(&mut PipeIo<'a>) -> io::Result<T>) -> io::Result<T> {
        let Some(id) = self.id else {
            return call(&mut self.io);
        };
        set_deadline(id, Some(Instant::now() + self.limit));
        let result = call(&mut self.io);
        let expired = set_deadline(id, None);
        match result {
            Err(e) if expired && e.raw_os_error() == Some(ERROR_OPERATION_ABORTED.0.cast_signed()) => Err(
                io::Error::new(io::ErrorKind::TimedOut, "the instant search service stopped answering"),
            ),
            other => other,
        }
    }
}

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.call(|io| io.read(buf))
    }
}

impl Write for Watched<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let step = &buf[..buf.len().min(WRITE_STEP)];
        self.call(|io| io.write(step))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            // The thread's handle closes under the lock, so the watchdog never uses a closed one.
            lock_waits().entries.retain(|entry| entry.id != id);
        }
    }
}
