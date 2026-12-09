//! Where Media Foundation tells the engine's events: on its own threads, so each is only posted to the thread that
//! plays.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::Msg;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use windows::Win32::Media::MediaFoundation::{IMFMediaEngineNotify, IMFMediaEngineNotify_Impl};
use windows::core::implement;

#[implement(IMFMediaEngineNotify)]
pub(super) struct Notify {
    pub(super) inbox: Mutex<Sender<Msg>>,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> windows::core::Result<()> {
        if let Ok(inbox) = self.inbox.lock() {
            let _ = inbox.send(Msg::Notify { event, param1, param2 });
        }
        Ok(())
    }
}
