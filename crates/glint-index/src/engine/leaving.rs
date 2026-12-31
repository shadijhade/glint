//! Letting go of a drive that Windows is about to take out. The index keeps the volume open for as long as it follows the
//! drive, and with that alone a USB hard disk could never be ejected.

use super::follow::{Restart, retry};
use super::stop::{Woken, poke_bit};
use super::{Engine, Slot};
use crate::volume::Volume;
use crate::win::{Removal, RemovalNotice};
use std::io;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long Windows is kept waiting for the index to let go. With the volume still open after that, Windows says that the
/// disk is in use.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long to wait for Windows to say what became of the drive. It asks every program that has something open there.
const UNTIL_OVER: Duration = Duration::from_secs(60);

/// Whether the index has a drive's volume open, and whether Windows has asked for the drive.
#[derive(Debug, Default)]
pub(super) struct Leaving {
    state: Mutex<State>,
    let_go: Condvar,
}

#[derive(Debug, Default)]
struct State {
    open: bool,
    asked: bool,
    /// The drive that was asked for stayed, or is gone.
    over: bool,
}

impl Leaving {
    /// Whether Windows has asked for the drive since the volume was opened.
    pub(super) fn asked(&self) -> bool {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).asked
    }

    /// The volume is open from here on. It ends when what this gives drops.
    pub(super) fn opened(&self) -> Open<'_> {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = State {
            open: true,
            ..State::default()
        };
        Open(self)
    }

    /// Asks for the drive, wakes the thread that follows it with `wake`, and waits until the volume is closed, for as long
    /// as `patience`. Whether it is closed.
    pub(super) fn ask(&self, wake: impl FnOnce(), patience: Duration) -> bool {
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            (state.asked, state.over) = (true, false);
        }
        wake();
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = self.let_go.wait_timeout_while(state, patience, |state| state.open);
        !waited.unwrap_or_else(PoisonError::into_inner).0.open
    }

    /// Windows is done with the drive that it asked for.
    pub(super) fn end(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).over = true;
    }

    fn is_over(&self) -> bool {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).over
    }
}

/// Says that the volume is closed when it drops.
pub(super) struct Open<'a>(&'a Leaving);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner).open = false;
        self.0.let_go.notify_all();
    }
}

/// A drive's volume, open until Windows wants to take the drive out. The order of the fields is the order they drop in:
/// the volume closes, and then that is said.
struct Held<'a> {
    volume: Volume,
    _open: Open<'a>,
}

impl Engine {
    /// Runs `follow` with the volume of the slot's drive, and closes the volume when it returns. `follow` has to return
    /// soon when the drive [`must end`](Engine::must_end).
    ///
    /// # Errors
    ///
    /// Those of `follow`, and `Retry` when the drive can't be opened or Windows asked for it: it is opened again later, in
    /// case it stayed.
    pub(super) fn with_volume(
        &self,
        slot: &Slot,
        follow: impl FnOnce(&Volume) -> Result<(), Restart>,
    ) -> Result<(), Restart> {
        let volume = Volume::open(slot.letter).map_err(|e| retry("can't open the drive", &e))?;
        let held = Held {
            _open: slot.leaving.opened(),
            volume,
        };
        // None when Windows didn't take it. The disk then has to be pulled out, or instant search turned off.
        let notice = self.notice(slot, &held.volume);
        let followed = follow(&held.volume);
        // The notice ends after the volume is closed, as it waits for the question that waits for that, and once Windows is
        // done with the drive, which it tells nobody whose notice has ended: opened before that, the drive couldn't leave.
        drop(held);
        self.wait_until_over(slot, UNTIL_OVER);
        drop(notice);
        if slot.leaving.asked() && !self.stop.is_set() {
            return Err(Restart::Retry("Windows is taking the drive out".into()));
        }
        followed
    }

    /// Has Windows ask before it takes the drive of `volume` out.
    fn notice(&self, slot: &Slot, volume: &Volume) -> Option<RemovalNotice> {
        let (leaving, stop, bit) = (slot.leaving.clone(), self.stop.shared(), poke_bit(slot.letter));
        let told = move |said| match said {
            Removal::Asked => {
                leaving.ask(|| stop.poke(bit), PATIENCE);
            }
            Removal::Over => {
                leaving.end();
                stop.poke(bit);
            }
        };
        let failed = |e: io::Error| {
            let letter = slot.letter;
            self.log.line(&format!(
                "{letter}: Windows won't ask before the drive is taken out ({e}), so it can't be ejected"
            ));
        };
        volume.on_removal(told).map_err(failed).ok()
    }

    /// Waits until Windows is done with the drive that it asked for, the service stops, or `time` has passed.
    pub(super) fn wait_until_over(&self, slot: &Slot, time: Duration) {
        let until = Instant::now() + time;
        while slot.leaving.asked() && !slot.leaving.is_over() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || self.stop.wait_poke(poke_bit(slot.letter), left) == Woken::Stopped {
                return;
            }
        }
    }

    /// Whether following the slot's drive has to end now: the service stops, or Windows wants to take the drive out.
    pub(super) fn must_end(&self, slot: &Slot) -> bool {
        self.stop.is_set() || slot.leaving.asked()
    }
}
