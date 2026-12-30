//! Gives the heap's free memory back to Windows once the service is quiet.
//!
//! Windows' heap keeps much of what a burst of work frees, for the next allocation, and keeps it for as long as
//! the process lives. A search that matched half a million names with long paths left a service whose index
//! took 155 MB holding 490 MB; `win::trim_heaps` brought that back to 176 MB. The trim waits until the requests
//! have stopped: a search typed letter by letter is a request per letter, and a trim between two of them would
//! only make the next one ask Windows for the same memory again.

use super::Engine;
use super::stop::{TRIM_POKE, Woken};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How long nothing must have asked for a trim before it is made.
pub(super) const QUIET: Duration = Duration::from_secs(2);

/// How long the trimming thread sleeps at most while no trim is asked for: a wait needs an end.
const IDLE: Duration = Duration::from_hours(1);

impl Engine {
    /// Notes that work which used the heap has ended. The heap is trimmed once no more of it has ended for a while.
    pub(super) fn trim_later(&self) {
        self.stop.poke(TRIM_POKE);
    }

    /// Runs `trim` each time `quiet` has passed since the last [`trim_later`](Self::trim_later) with no request
    /// running, until the service stops. Takes its own thread.
    pub(super) fn trim_when_quiet(&self, quiet: Duration, trim: &dyn Fn()) {
        let mut asked = false;
        loop {
            match self.stop.wait_poke(TRIM_POKE, if asked { quiet } else { IDLE }) {
                Woken::Stopped => return,
                Woken::Poked(_) => asked = true,
                Woken::TimedOut if asked && self.active_requests.load(Ordering::Relaxed) == 0 => {
                    trim();
                    asked = false;
                }
                Woken::TimedOut => {}
            }
        }
    }
}
