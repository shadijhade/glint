//! Times the calls into previewers, so that one that hangs is noticed.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Until when a call may take.
#[derive(Clone, Copy, Debug)]
struct Limit {
    patience: Duration,
    until: Instant,
}

impl Limit {
    fn from_now(patience: Duration) -> Self {
        Self {
            patience,
            until: Instant::now() + patience,
        }
    }
}

/// The call into a previewer that runs now, as the thread that calls tells the one that watches.
#[derive(Debug, Default)]
pub(super) struct Watch {
    call: Mutex<Option<Limit>>,
    begun: Condvar,
}

/// A call that is timed until this is dropped, however it ends.
#[derive(Debug)]
pub(super) struct Timed<'a> {
    watch: &'a Watch,
    /// The call that this one is inside, if it is.
    around: Option<Limit>,
}

impl Watch {
    /// Times a call that may take as long as `patience`.
    pub(super) fn time(&self, patience: Duration) -> Timed<'_> {
        let around = self.call().replace(Limit::from_now(patience));
        self.begun.notify_one();
        Timed { watch: self, around }
    }

    /// Waits until a call has taken longer than it may. It is then given the same time again, as it may be several calls
    /// in a row, of which only one is cancelled at a time.
    pub(super) fn wait_for_hung(&self) {
        let mut call = self.call();
        loop {
            call = if let Some(limit) = call.as_mut() {
                let left = limit.until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    *limit = Limit::from_now(limit.patience);
                    return;
                }
                let waited = self.begun.wait_timeout(call, left);
                waited.unwrap_or_else(PoisonError::into_inner).0
            } else {
                self.begun.wait(call).unwrap_or_else(PoisonError::into_inner)
            };
        }
    }

    fn call(&self) -> MutexGuard<'_, Option<Limit>> {
        self.call.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Timed<'_> {
    fn drop(&mut self) {
        *self.watch.call() = self.around;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};

    /// A moment a call may take, and one that is surely longer.
    const SHORT: Duration = Duration::from_millis(30);
    const LONG: Duration = Duration::from_secs(10);

    /// A watch, and what its watcher says each time a call hangs.
    fn watched() -> (Arc<Watch>, Receiver<Instant>) {
        let watch = Arc::new(Watch::default());
        let (hung, told) = channel();
        let watcher = Arc::clone(&watch);
        std::thread::spawn(move || {
            loop {
                watcher.wait_for_hung();
                if hung.send(Instant::now()).is_err() {
                    return;
                }
            }
        });
        (watch, told)
    }

    #[test]
    fn a_call_is_hung_once_it_took_longer_than_it_may_and_again_each_time_it_does() {
        let (watch, told) = watched();
        let began = Instant::now();
        let call = watch.time(SHORT);
        let first = told.recv_timeout(LONG).expect("the call hangs");
        assert!(first.duration_since(began) >= SHORT);
        let second = told.recv_timeout(LONG).expect("the one after it hangs too");
        assert!(second.duration_since(first) >= SHORT / 2);
        drop(call);
    }

    #[test]
    fn a_call_that_ended_never_hangs_even_when_it_ended_in_a_panic() {
        // On a PC that has much to do, a call that does nothing takes a while too.
        let may = Duration::from_secs(1);
        let (watch, told) = watched();
        drop(watch.time(may));
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _call = watch.time(may);
            std::panic::resume_unwind(Box::new("a call that panics"));
        }));
        assert!(panicked.is_err());
        let silence = may + may / 2;
        assert_eq!(told.recv_timeout(silence).err(), Some(RecvTimeoutError::Timeout));
    }

    #[test]
    fn a_call_inside_another_leaves_the_outer_one_timed() {
        let (watch, told) = watched();
        let outer = watch.time(SHORT * 4);
        drop(watch.time(LONG));
        told.recv_timeout(LONG).expect("the outer call hangs");
        drop(outer);
    }
}
