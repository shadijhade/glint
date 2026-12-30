//! Slow work of Windows' copy engine for tests, with Windows' own window and questions, as other programs have it.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use crate::com::sta;
use crate::shell::ShellItem;
use crate::window::{Hwnd, each_top_level};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_NOCONFIRMATION, FileOperation, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem,
};
use windows::core::{HRESULT, PCWSTR, Ref, implement};

/// What a program has Windows do with the files of a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// Copies them into a folder.
    Copy,
    /// Copies them into a folder that has one of the same name as the last. Windows asks about it once it has copied the
    /// others.
    CopyWithOneTaken,
    /// Deletes them for good, and asks first.
    Delete,
    /// Deletes them for good without a question.
    DeleteAtOnce,
}

/// Waits before each item.
#[implement(IFileOperationProgressSink)]
struct Slow(Duration);

impl Slow {
    fn wait(&self) {
        std::thread::sleep(self.0);
    }
}

impl IFileOperationProgressSink_Impl for Slow_Impl {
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
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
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
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.wait();
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        self.wait();
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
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

/// The folder in `folder` that the files of a test are in, and the one that they are copied into.
#[must_use]
pub fn from_and_to(folder: &Path) -> (PathBuf, PathBuf) {
    (folder.join("from here"), folder.join("to there"))
}

/// Has Windows do `work` with `files` new files in `folder`, waiting for as long as `each` before each of them. Says
/// whether it did all of it, which it didn't when someone cancelled. Its window and its questions are on the desktop that
/// this process was started on, so this is for one that [`unseen`](crate::desktop::unseen) runs.
///
/// # Panics
///
/// When the files can't be made, or Windows refuses the work.
#[must_use]
pub fn done(work: Work, folder: &Path, files: usize, each: Duration) -> bool {
    let (from, to) = from_and_to(folder);
    std::fs::create_dir_all(&from).expect("a folder of the test's");
    std::fs::create_dir_all(&to).expect("a folder of the test's");
    let files: Vec<PathBuf> = (0..files)
        .map(|number| from.join(format!("file {number:03}.txt")))
        .collect();
    for file in &files {
        std::fs::write(file, vec![b'g'; 20_000]).expect("a file of the test's");
    }
    if work == Work::CopyWithOneTaken
        && let Some(last) = files.last()
    {
        std::fs::write(to.join(last.file_name().expect("its name")), "another").expect("a file of the test's");
    }
    sta();
    let item = |path: &Path| ShellItem::from_path(path).expect("a shell item");
    let into = item(&to);
    // SAFETY: an engine of this thread's own, which is in an apartment, given items, a sink and flags. The sink lives as
    // long as the engine needs it.
    unsafe {
        let engine: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).expect("an engine");
        engine
            .Advise(&IFileOperationProgressSink::from(Slow(each)))
            .expect("the engine takes the sink");
        let flags = match work {
            Work::DeleteAtOnce => FOF_NOCONFIRMATION,
            Work::Copy | Work::CopyWithOneTaken | Work::Delete => FILEOPERATION_FLAGS(0),
        };
        engine.SetOperationFlags(flags).expect("the flags");
        for file in &files {
            let file = item(file);
            match work {
                Work::Copy | Work::CopyWithOneTaken => engine.CopyItem(file.get(), into.get(), None, None),
                Work::Delete | Work::DeleteAtOnce => engine.DeleteItem(file.get(), None),
            }
            .expect("the engine takes the file");
        }
        let performed = engine.PerformOperations();
        let aborted = engine.GetAnyOperationsAborted().expect("the engine says how it went");
        performed.is_ok() && !aborted.as_bool()
    }
}

/// The top-level window, seen or not, of which `is` says so.
pub fn window_where(is: impl Fn(Hwnd) -> bool) -> Option<Hwnd> {
    let mut found = None;
    each_top_level(|window| {
        if is(window) {
            found = Some(window);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    found
}
