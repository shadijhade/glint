//! The place that a menu of the shell's is told it is in: a window.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use crate::window::Hwnd;
use windows::Win32::Foundation::{E_NOTIMPL, HWND};
use windows::Win32::System::Ole::{IOleWindow, IOleWindow_Impl};
use windows::core::{BOOL, Result, implement};

/// A window, for whoever asks a menu where it is.
#[implement(IOleWindow)]
pub(super) struct Site(Hwnd);

impl Site {
    pub(super) fn new(window: Hwnd) -> Self {
        Self(window)
    }
}

impl IOleWindow_Impl for Site_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.0.get())
    }

    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
