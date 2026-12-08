//! Hears from the copy engine what became of each item: where the copy, the moved or renamed
//! item or the Recycle Bin entry ended up (after "Keep both" or a "- Copy" name, too).

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::super::Done;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH,
};
use windows::core::{HRESULT, PCWSTR, Ref, implement};

#[implement(IFileOperationProgressSink)]
#[derive(Default)]
pub(super) struct Track {
    pub(super) done: Mutex<Vec<Done>>,
}

impl Track {
    fn note(&self, item: &Ref<'_, IShellItem>, hr: HRESULT, created: &Ref<'_, IShellItem>, name: SIGDN) {
        if hr.is_err() {
            return;
        }
        if let Some(from) = item.as_ref().and_then(|i| display(i, SIGDN_FILESYSPATH)) {
            self.done.lock().unwrap_or_else(PoisonError::into_inner).push(Done {
                from,
                to: created.as_ref().and_then(|i| display(i, name)),
            });
        }
    }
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
        hr: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, hr, &created, SIGDN_FILESYSPATH);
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
        hr: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, hr, &created, SIGDN_FILESYSPATH);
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
        hr: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, hr, &created, SIGDN_FILESYSPATH);
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        hr: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        // A recycled item lives on in the Recycle Bin, which only its shell name reaches.
        self.note(&item, hr, &created, SIGDN_DESKTOPABSOLUTEPARSING);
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

/// The item's path, with every unit of its name, even an unpaired surrogate.
fn display(item: &IShellItem, name: SIGDN) -> Option<PathBuf> {
    // SAFETY: `item` is a live interface; the name it returns is a NUL-terminated string Windows allocated, copied
    // and then freed once with `CoTaskMemFree`.
    unsafe {
        let text = item.GetDisplayName(name).ok()?;
        let owned = PathBuf::from(OsString::from_wide(text.as_wide()));
        CoTaskMemFree(Some(text.0 as *const _));
        Some(owned)
    }
}
