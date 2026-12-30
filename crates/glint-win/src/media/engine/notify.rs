//! Where Media Foundation tells the engine's events: on its own threads, so each is only posted to the thread that
//! plays.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::Msg;
use std::sync::mpsc::Sender;
use windows::Win32::Media::MediaFoundation::{IMFMediaEngineNotify, IMFMediaEngineNotify_Impl};
use windows::core::implement;

#[implement(IMFMediaEngineNotify)]
pub(super) struct Notify {
    /// The thread that plays; a `Sender` is `Sync`, so Media Foundation's threads send on it as it is.
    pub(super) inbox: Sender<Msg>,
    /// Which of the session's engines it is for, as in [`Msg::Notify`].
    pub(super) engine: u32,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> windows::core::Result<()> {
        let engine = self.engine;
        // A send fails only once the thread that plays has dropped its end, when nothing is left to tell.
        let _ = self.inbox.send(Msg::Notify {
            engine,
            event,
            param1,
            param2,
        });
        Ok(())
    }
}
