//! The one way to let a message go when its channel won't take it, with the reason in the call.
//!
//! A send fails when the receiver has gone, or when a bounded channel is full. Where that is expected, the call names
//! why nothing is lost. A failure its reason doesn't cover is noted in the crash log, as a failure Glint carries on
//! from.

use std::fmt::Display;

/// Why a message that its channel wouldn't take is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unheard {
    /// No one waits for it any more: what it was for (a search, a job, a dialog, the window) was left or closed. A
    /// channel that was full instead isn't expected, and is noted.
    Left,
    /// It only matters if it is taken now: one like it is already waiting (a change to look at), or it is a cue that
    /// is worse late than missed. A full channel and a closed one are both expected.
    Skippable,
    /// What it asks for is done another way once its receiver has gone: the state that the saver's missing worker
    /// would have written is written by its flush, when Glint quits. A channel that was full instead isn't expected,
    /// and is noted.
    Covered,
}

/// A failed send, on any of the channels the window uses.
pub(crate) trait SendFailure: Display {
    /// Whether the receiver had gone, rather than the channel being full.
    fn closed(&self) -> bool;
}

impl<T> SendFailure for async_channel::TrySendError<T> {
    fn closed(&self) -> bool {
        self.is_closed()
    }
}

impl<T> SendFailure for async_channel::SendError<T> {
    fn closed(&self) -> bool {
        true
    }
}

impl<T> SendFailure for std::sync::mpsc::TrySendError<T> {
    fn closed(&self) -> bool {
        matches!(self, std::sync::mpsc::TrySendError::Disconnected(_))
    }
}

impl<T> SendFailure for std::sync::mpsc::SendError<T> {
    fn closed(&self) -> bool {
        true
    }
}

/// Lets the failed send in `sent` go for the reason `why` names, and notes one that the reason doesn't cover.
pub(crate) fn unheard<E: SendFailure>(sent: Result<(), E>, why: Unheard) {
    if let Err(failure) = sent
        && lost(&failure, why)
    {
        glint_core::crash::note(format_args!("a message was lost ({why:?}): {failure}"));
    }
}

/// Whether `failure` lost a message in a way that `why` doesn't account for.
fn lost(failure: &impl SendFailure, why: Unheard) -> bool {
    match why {
        Unheard::Left | Unheard::Covered => !failure.closed(),
        Unheard::Skippable => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listener_that_left_loses_nothing_and_a_full_channel_does() {
        let (sender, receiver) = async_channel::bounded::<u8>(1);
        assert_eq!(sender.try_send(1), Ok(()));
        let full = sender.try_send(2).expect_err("full");
        assert!(
            lost(&full, Unheard::Left),
            "a full channel where only a left listener was expected"
        );
        assert!(!lost(&full, Unheard::Skippable));
        assert!(lost(&full, Unheard::Covered), "only a gone receiver is covered");
        drop(receiver);
        let closed = sender.try_send(3).expect_err("closed");
        assert!(!lost(&closed, Unheard::Left));
        assert!(!lost(&closed, Unheard::Skippable));
        assert!(!lost(&closed, Unheard::Covered));
        let sent = sender.send_blocking(4).expect_err("closed");
        assert!(!lost(&sent, Unheard::Left));
    }

    #[test]
    fn the_standard_channels_tell_full_from_closed_too() {
        let (sender, receiver) = std::sync::mpsc::sync_channel::<u8>(1);
        assert_eq!(sender.try_send(1), Ok(()));
        let full = sender.try_send(2).expect_err("full");
        assert!(lost(&full, Unheard::Left));
        drop(receiver);
        let closed = sender.try_send(3).expect_err("closed");
        assert!(!lost(&closed, Unheard::Left));
        let sent = sender.send(4).expect_err("closed");
        assert!(!lost(&sent, Unheard::Left));
    }
}
