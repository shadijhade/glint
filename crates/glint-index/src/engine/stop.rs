//! The service's stop signal, which wakes sleeping threads, and the pokes a drive's journal watcher sends.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// The state of a `Stop`: whether it is set, and which drives' watchers have poked.
#[derive(Debug, Default)]
struct StopState {
    stopped: bool,
    /// One bit for each drive letter (`poke_bit`), set by that drive's watcher.
    pokes: u32,
}

/// The part of `Stop` shared with threads that wake a sleeper, such as a drive's journal watcher.
#[derive(Debug, Default)]
pub struct StopShared {
    state: Mutex<StopState>,
    wake: Condvar,
}

/// Why `StopShared::wait_poke` returned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Woken {
    Stopped,
    Poked,
    TimedOut,
}

/// The bit poked when work that used the heap has ended (trim.rs). The drive letters take the 26 bits below it.
pub(super) const TRIM_POKE: u32 = 1 << 26;

/// The bit a drive's watcher pokes. It is 0 for a non-letter, which has no watcher.
pub(super) fn poke_bit(letter: char) -> u32 {
    let letter = letter.to_ascii_uppercase();
    if letter.is_ascii_uppercase() {
        1 << (letter as u8 - b'A')
    } else {
        0
    }
}

impl StopShared {
    pub fn set(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).stopped = true;
        self.wake.notify_all();
    }

    pub fn is_set(&self) -> bool {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).stopped
    }

    /// Sleeps up to `time`. True if the signal was set meanwhile.
    pub fn sleep(&self, time: Duration) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        self.wake
            .wait_timeout_while(state, time, |s| !s.stopped)
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .stopped
    }

    pub fn wait(&self) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        drop(
            self.wake
                .wait_while(state, |s| !s.stopped)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// Sets `bit` and wakes any waiter. A poke made before the wait begins is kept.
    pub(super) fn poke(&self, bit: u32) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).pokes |= bit;
        self.wake.notify_all();
    }

    pub(super) fn clear_poke(&self, bit: u32) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).pokes &= !bit;
    }

    /// Sleeps until the signal is set, `bit` is poked (and cleared), or `time` has passed.
    /// Another drive's poke doesn't end the wait.
    pub(super) fn wait_poke(&self, bit: u32, time: Duration) -> Woken {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self
            .wake
            .wait_timeout_while(state, time, |s| !s.stopped && s.pokes & bit == 0)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        if state.stopped {
            Woken::Stopped
        } else if state.pokes & bit != 0 {
            state.pokes &= !bit;
            Woken::Poked
        } else {
            Woken::TimedOut
        }
    }
}

/// A stop signal that sleeping threads wake up for.
#[derive(Debug, Default)]
pub struct Stop {
    shared: Arc<StopShared>,
}

impl Stop {
    /// The shared part, for another thread to poke a sleeper.
    pub(super) fn shared(&self) -> Arc<StopShared> {
        self.shared.clone()
    }
}

impl std::ops::Deref for Stop {
    type Target = StopShared;
    fn deref(&self) -> &StopShared {
        &self.shared
    }
}
