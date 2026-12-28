//! The progress sink to which the copy engine reports where each item went, such as the copy, the item moved or
//! renamed, or its entry in the Recycle Bin, after "Keep both" or a "- Copy" name too.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::Done;
use crate::shell::{device, display_name};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use windows::Win32::UI::Shell::{
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH,
};
use windows::core::{HRESULT, PCWSTR, Ref, implement};

/// Keeps what the engine reports about each item.
#[implement(IFileOperationProgressSink)]
#[derive(Default)]
pub(super) struct Track {
    done: Mutex<Vec<Done>>,
}

impl Track {
    /// What the engine reported so far, taken out.
    pub(super) fn take_done(&self) -> Vec<Done> {
        std::mem::take(&mut *self.done.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Notes, for a `Post…Item` method, that `item` went to `created` by its name of kind `name`, when the operation
    /// worked.
    fn note(&self, item: &Ref<'_, IShellItem>, result: HRESULT, created: &Ref<'_, IShellItem>, name: SIGDN) {
        if result.is_err() {
            return;
        }
        if let Some(from) = path(item, SIGDN_FILESYSPATH) {
            let to = path(created, name);
            self.done
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Done { from, to });
        }
    }
}

/// The name of kind `kind` of the item that `item` refers to, as a path. `None` for no item, or one without the name.
fn path(item: &Ref<'_, IShellItem>, kind: SIGDN) -> Option<PathBuf> {
    let item = item.as_ref()?;
    // What is on a phone or a camera has another path, and what the Recycle Bin's items go by isn't one.
    device::path_of(item).or_else(|| display_name(item, kind).map(PathBuf::from))
}

impl IFileOperationProgressSink_Impl for Track_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, result, &created, SIGDN_FILESYSPATH);
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, result, &created, SIGDN_FILESYSPATH);
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, result, &created, SIGDN_FILESYSPATH);
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        result: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        // A recycled item lives on in the Recycle Bin, which only its shell name reaches.
        self.note(&item, result, &created, SIGDN_DESKTOPABSOLUTEPARSING);
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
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
}
