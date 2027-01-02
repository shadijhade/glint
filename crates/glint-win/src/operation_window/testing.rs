//! Slow work of Windows' copy engine for tests, with Windows' own window and questions, as other programs have it.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::{BAR, CLASS};
use crate::com::sta;
use crate::file_dialog::testing::wait;
use crate::message::{self, AppMessage, Procedure, Window};
use crate::shell::{ShellItem, indirect_string};
use crate::window::{Hwnd, each_top_level};
use glint_num::size_u32;
use std::fs::File;
use std::ops::ControlFlow;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::UI::Controls::{ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FO_COPY, FO_DELETE, FOF_NOCONFIRMATION, FileOperation, IFileOperation,
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SHFILEOPSTRUCTW, SHFileOperationW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, HMENU, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, implement, w};

/// What a program has Windows do with the files of a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// Copies them into a folder.
    Copy,
    /// Copies them into a folder that has one of the same name as the last. Windows asks about it once it has copied the
    /// others.
    CopyWithOneTaken,
    /// Copies them, of which the last has gone by the time that Windows comes to it. It asks about that.
    CopyWithOneGone,
    /// Deletes them for good, and asks first.
    Delete,
    /// Deletes them for good without a question.
    DeleteAtOnce,
    /// The same while the program has the last one open, which it has until [`let_go`]. Windows asks about that.
    DeleteWithOneInUse,
}

impl Work {
    pub(super) fn copies(self) -> bool {
        matches!(self, Self::Copy | Self::CopyWithOneTaken | Self::CopyWithOneGone)
    }

    fn flags(self) -> FILEOPERATION_FLAGS {
        match self {
            Self::DeleteAtOnce | Self::DeleteWithOneInUse => FOF_NOCONFIRMATION,
            Self::Copy | Self::CopyWithOneTaken | Self::CopyWithOneGone | Self::Delete => FILEOPERATION_FLAGS(0),
        }
    }
}

/// Makes `count` new files in `folder`, and what else `work` needs to be there.
///
/// # Panics
///
/// When they can't be made.
fn files_for(work: Work, folder: &Path, count: usize) -> Vec<PathBuf> {
    let (from, to) = from_and_to(folder);
    std::fs::create_dir_all(&from).expect("a folder of the test's");
    std::fs::create_dir_all(&to).expect("a folder of the test's");
    let files: Vec<PathBuf> = (0..count)
        .map(|number| from.join(format!("file {number:03}.txt")))
        .collect();
    for file in &files {
        std::fs::write(file, vec![b'g'; 20_000]).expect("a file of the test's");
    }
    let last = files.last().expect("a test has files");
    match work {
        Work::CopyWithOneTaken => {
            let taken = to.join(last.file_name().expect("its name"));
            std::fs::write(taken, "another").expect("a file of the test's");
        }
        Work::DeleteWithOneInUse => {
            let open = File::options().read(true).share_mode(0).open(last);
            let open = open.expect("a file of the test's");
            let let_go = folder.join(LET_GO);
            std::thread::spawn(move || {
                while !let_go.exists() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                drop(open);
                let _ = std::fs::remove_file(let_go);
            });
        }
        Work::Copy | Work::CopyWithOneGone | Work::Delete | Work::DeleteAtOnce => {}
    }
    files
}

/// The file in a test's folder that says that the program is to close what it has open. The program deletes it once it has.
const LET_GO: &str = "let go";

/// Has the program that does [`Work::DeleteWithOneInUse`] in `folder` close the file that it has open.
///
/// # Panics
///
/// When it doesn't.
pub fn let_go(folder: &Path) {
    let told = folder.join(LET_GO);
    std::fs::write(&told, "").expect("a file of the test's");
    wait("the end of the file's use", || (!told.exists()).then_some(()));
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

/// Whether `title`, which Windows wrote, has each of `names`. Its words are only known for a Windows in English: in another
/// language the title is taken as it is, as long as there is one.
#[must_use]
pub fn is_titled(title: &str, names: &[&str]) -> bool {
    let is_english =
        crate::locale::user_languages().is_ok_and(|all| all.first().is_some_and(|name| name.starts_with("en")));
    !title.is_empty() && (!is_english || names.iter().all(|name| title.contains(name)))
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
    let files = files_for(work, folder, files);
    sta();
    let item = |path: &Path| ShellItem::from_path(path).expect("a shell item");
    let into = item(&from_and_to(folder).1);
    // SAFETY: an engine of this thread's own, which is in an apartment, given items, a sink and flags. The sink lives as
    // long as the engine needs it.
    unsafe {
        let engine: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).expect("an engine");
        engine
            .Advise(&IFileOperationProgressSink::from(Slow(each)))
            .expect("the engine takes the sink");
        engine.SetOperationFlags(work.flags()).expect("the flags");
        for file in &files {
            let file = item(file);
            if work.copies() {
                engine.CopyItem(file.get(), into.get(), None, None)
            } else {
                engine.DeleteItem(file.get(), None)
            }
            .expect("the engine takes the file");
        }
        if let (Work::CopyWithOneGone, Some(last)) = (work, files.last()) {
            std::fs::remove_file(last).expect("a file of the test's");
        }
        let performed = engine.PerformOperations();
        let aborted = engine.GetAnyOperationsAborted().expect("the engine says how it went");
        performed.is_ok() && !aborted.as_bool()
    }
}

/// The same as [`done`] by the call that programs had for it before `IFileOperation`, and that many still use. It doesn't
/// wait before the files.
///
/// # Panics
///
/// When the files can't be made.
#[must_use]
pub fn done_as_before(work: Work, folder: &Path, files: usize) -> bool {
    let files = files_for(work, folder, files);
    if let (Work::CopyWithOneGone, Some(last)) = (work, files.last()) {
        std::fs::remove_file(last).expect("a file of the test's");
    }
    // Each path ends with a zero, and the last one with two.
    let list = |paths: &[PathBuf]| -> Vec<u16> {
        let each = paths.iter().flat_map(|path| path.as_os_str().encode_wide().chain([0]));
        each.chain([0]).collect()
    };
    let (from, to) = (list(&files), list(&[from_and_to(folder).1]));
    let flags = u16::try_from(work.flags().0).expect("the flags of the older call");
    let mut asked = SHFILEOPSTRUCTW {
        wFunc: if work.copies() { FO_COPY } else { FO_DELETE },
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR(to.as_ptr()),
        fFlags: flags,
        ..Default::default()
    };
    sta();
    // SAFETY: `asked` is a local that the call reads and writes, and both lists live until it returns.
    let failed = unsafe { SHFileOperationW(&raw mut asked) };
    // The structure is packed.
    let aborted = asked.fAnyOperationsAborted;
    failed == 0 && !aborted.as_bool()
}

struct Kept;

impl Procedure for Kept {
    fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
        None
    }
}

/// Does what File Explorer does, which keeps its window for the next operation, and with it the title that it had last:
/// here that of a question about a file in use. The next one begins once there is the folder that the files of a test are
/// in ([`from_and_to`]), and draws nothing. This goes on until the program is stopped.
///
/// # Panics
///
/// When Windows doesn't make what is needed.
pub fn keep_a_window(folder: &Path) -> ! {
    let title = indirect_string("@shell32.dll,-16706").expect("Windows has the text");
    let window = Window::hidden::<Kept>(CLASS, &title).expect("a window");
    let (from, _) = from_and_to(folder);
    let mut has_begun = false;
    loop {
        message::wait(Duration::from_millis(5)).expect("it waits");
        if !has_begun && from.exists() {
            has_begun = true;
            make_bar(window.handle());
        }
    }
}

/// Does what a process of File Explorer does that has folders open, and no window for its operations, which another process
/// shows: it has a question about one of them open in a dialog box. Nobody can answer this one, and it stays until the program
/// is stopped.
///
/// # Panics
///
/// When Windows doesn't make what is needed.
pub fn ask_for_another() -> ! {
    let make = |class: PCWSTR, style: WINDOW_STYLE, parent: Option<Hwnd>, id: i32| {
        // A control has its number in the place of a menu.
        let id = (id != 0).then(|| HMENU(std::ptr::without_provenance_mut(id.unsigned_abs() as usize)));
        // SAFETY: a class of Windows' own, whose name is static, a parent of this thread's or none, and no creation data.
        let made = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                None,
                style,
                0,
                0,
                100,
                100,
                parent.map(Hwnd::get),
                id,
                None,
                None,
            )
        };
        Hwnd::from(made.expect("a window"))
    };
    let question = make(w!("#32770"), WS_POPUP | WS_VISIBLE, None, 0);
    for part in crate::delete_question::PARTS {
        make(w!("Static"), WS_CHILD, Some(question), part);
    }
    loop {
        message::wait(Duration::from_millis(5)).expect("it waits");
    }
}

/// Makes the bar of an operation in `window`, which is one of this thread's. It goes with the window.
///
/// # Panics
///
/// When Windows makes none.
fn make_bar(window: Hwnd) {
    let bars = INITCOMMONCONTROLSEX {
        dwSize: size_u32::<INITCOMMONCONTROLSEX>(),
        dwICC: ICC_PROGRESS_CLASS,
    };
    // SAFETY: `bars` is a local with its size set, which the call only reads.
    let are_there = unsafe { InitCommonControlsEx(&raw const bars) };
    assert!(are_there.as_bool(), "Windows has bars");
    // SAFETY: a class that Windows has registered, whose name lives until the call returns, and no text or creation data.
    let bar = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            &HSTRING::from(BAR),
            None,
            WS_CHILD,
            0,
            0,
            10,
            10,
            Some(window.get()),
            None,
            None,
            None,
        )
    };
    bar.expect("a bar");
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
