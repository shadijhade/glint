//! What the copy engine is given in the place of Windows' own progress window: it shows nothing, and tells a [`Watch`] what
//! the window would show.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use crate::shell::display_name;
use std::ffi::OsString;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::PropertiesSystem::{PDOPS_CANCELLED, PDOPS_RUNNING, PDOPSTATUS};
use windows::Win32::UI::Shell::{
    IOperationsProgressDialog, IOperationsProgressDialog_Impl, IShellItem, PDM_ERRORSBLOCKING, PDM_PREFLIGHT,
    SIGDN_PARENTRELATIVEPARSING, SPACTION,
};
use windows::core::{Ref, implement};

/// How far the engine is with a batch. Each pair is what is done and what there is to do, as far as the engine has counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// The work as the engine weighs it: the bytes, and something for each item.
    pub points: (u64, u64),
    /// The bytes to copy or to delete.
    pub bytes: (u64, u64),
    /// The files and folders, with those that are in the folders.
    pub items: (u64, u64),
}

/// What the engine is at with a batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// It counts what there is to do.
    #[default]
    Counting,
    /// It does it.
    Working,
    /// It asks about what it couldn't do, in a window of its own.
    Asking,
}

/// Hears how a batch goes ([`CopyEngine::watched_by`](super::CopyEngine::watched_by)). The engine calls each of these on the
/// thread that performs the batch, and stands still until it returns.
pub trait Watch: Send + Sync {
    /// The engine is at `phase` now.
    fn enters(&self, phase: Phase);

    /// The engine is as far as `progress`.
    fn is_at(&self, progress: Progress);

    /// The engine has come to the item called `name`.
    fn comes_to(&self, name: OsString);

    /// Whether the batch is to go on: at the first no, it stops where it is. The engine asks all the time, in the middle of
    /// a large file too, so an answer that is long in coming holds the batch.
    fn goes_on(&self) -> bool;
}

/// The engine's progress window that isn't one.
#[implement(IOperationsProgressDialog)]
pub(super) struct Report {
    watch: Box<dyn Watch>,
    began: Instant,
}

impl Report {
    pub(super) fn new(watch: Box<dyn Watch>) -> Self {
        Self {
            watch,
            began: Instant::now(),
        }
    }
}

impl IOperationsProgressDialog_Impl for Report_Impl {
    fn StartProgressDialog(&self, _: HWND, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn StopProgressDialog(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn SetOperation(&self, _: SPACTION) -> windows::core::Result<()> {
        Ok(())
    }
    fn SetMode(&self, mode: u32) -> windows::core::Result<()> {
        let is = |flag: i32| mode & flag.cast_unsigned() != 0;
        self.watch.enters(if is(PDM_ERRORSBLOCKING.0) {
            Phase::Asking
        } else if is(PDM_PREFLIGHT.0) {
            Phase::Counting
        } else {
            Phase::Working
        });
        Ok(())
    }
    fn UpdateProgress(
        &self,
        points: u64,
        all_points: u64,
        bytes: u64,
        all_bytes: u64,
        items: u64,
        all_items: u64,
    ) -> windows::core::Result<()> {
        self.watch.is_at(Progress {
            points: (points, all_points),
            bytes: (bytes, all_bytes),
            items: (items, all_items),
        });
        Ok(())
    }
    fn UpdateLocations(
        &self,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        item: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        // The folders come in a call of their own, without an item.
        if let Some(name) = item
            .as_ref()
            .and_then(|item| display_name(item, SIGDN_PARENTRELATIVEPARSING))
        {
            self.watch.comes_to(name);
        }
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn GetMilliseconds(&self, elapsed: *mut u64, remaining: *mut u64) -> windows::core::Result<()> {
        // SAFETY: each is null or the engine's own variable, which it reads once this returns.
        unsafe {
            if let Some(elapsed) = elapsed.as_mut() {
                *elapsed = u64::try_from(self.began.elapsed().as_millis()).unwrap_or(u64::MAX);
            }
            if let Some(remaining) = remaining.as_mut() {
                *remaining = 0;
            }
        }
        Ok(())
    }
    fn GetOperationStatus(&self) -> windows::core::Result<PDOPSTATUS> {
        // Never PDOPS_PAUSED: the engine fails with E_UNEXPECTED once it is through with the file that it is at.
        Ok(if self.watch.goes_on() {
            PDOPS_RUNNING
        } else {
            PDOPS_CANCELLED
        })
    }
}
