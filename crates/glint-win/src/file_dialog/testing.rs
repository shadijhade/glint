//! Windows' own dialogs for tests: one thread shows them on a desktop that nobody sees, as a program does, and another
//! uses them, as Glint uses another program's.

use super::{FileDialog, OldDialog, Question, TreeDialog, press_button};
use crate::desktop::leave_the_screen;
use crate::dialogs::{Pick, Picker};
use crate::shell::IdList;
use crate::window::{Hwnd, each_top_level};
use glint_num::size_u32;
use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use std::os::windows::ffi::OsStringExt as _;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_ENABLEHOOK, OFN_ENABLETEMPLATEHANDLE, OFN_EXPLORER,
    OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OFN_READONLY,
    OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{
    BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, FOLDERID_ComputerFolder, SHBrowseForFolderW,
    SHGetKnownFolderIDList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_SETCHECK, CB_ADDSTRING, CB_SETCURSEL, IDCANCEL, IDOK, SendDlgItemMessageW, WM_INITDIALOG,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// How long a dialog has to come, to change or to go: far more than it takes on a busy PC.
const SOON: Duration = Duration::from_secs(20);

/// Waits until `there` gives something.
///
/// # Panics
///
/// When it takes too long. `what` says what did.
pub fn wait<T>(what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(found) = there() {
            return found;
        }
        assert!(since.elapsed() < SOON, "{what} takes too long");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The folder of a test, with two files and a folder in it, deleted when this is dropped.
#[derive(Debug)]
pub struct Folder(pub PathBuf);

impl Folder {
    /// Makes it, with `name` and this process in its own name.
    ///
    /// # Panics
    ///
    /// When it can't be made.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("glint-file-dialog-{name}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("in it")).expect("a folder of the test's");
        for file in ["one.txt", "two, too.txt"] {
            std::fs::write(path.join(file), file).expect("a file of the test's");
        }
        // Windows writes some of the names in a path as it finds them on the disk.
        let found = std::fs::canonicalize(&path).ok().and_then(|found| {
            let found = found.to_str()?;
            Some(PathBuf::from(found.strip_prefix(r"\\?\").unwrap_or(found)))
        });
        Self(found.unwrap_or(path))
    }

    /// Makes a folder in it that Windows calls `called` and not by its name, and gives a folder in that one.
    ///
    /// # Panics
    ///
    /// When it can't be made.
    #[must_use]
    pub fn in_one_called(&self, called: &str) -> PathBuf {
        let plain = self.0.join("plain");
        let inner = plain.join("inner");
        std::fs::create_dir_all(&inner).expect("a folder of the test's");
        // What a folder is called is in a file in it, which Windows reads for a folder that is marked read-only.
        let says = format!("[.ShellClassInfo]\r\nLocalizedResourceName={called}\r\n");
        std::fs::write(plain.join("desktop.ini"), says).expect("a file of the test's");
        let mut marks = std::fs::metadata(&plain).expect("the folder").permissions();
        marks.set_readonly(true);
        std::fs::set_permissions(&plain, marks).expect("the folder's marks");
        inner
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A dialog of Windows' that a test shows and uses.
pub(super) trait Staged: Copy + Send {
    /// The dialog at `window`, once it is one.
    fn at(window: Hwnd) -> Option<Self>;

    /// Waits until it answers what a test asks of it.
    fn settle(&self);

    fn window(&self) -> Hwnd;

    /// What is in front of it.
    fn question(&self) -> Option<Question>;
}

impl Staged for FileDialog {
    fn at(window: Hwnd) -> Option<Self> {
        Self::at(window)
    }

    fn settle(&self) {
        // It answers nothing while it goes to its first folder.
        wait("its folder", || self.address().filter(|address| !address.is_empty()));
        wait("its first answer", || self.name().ok());
    }

    fn window(&self) -> Hwnd {
        Self::window(self)
    }

    fn question(&self) -> Option<Question> {
        Self::question(self)
    }
}

impl Staged for TreeDialog {
    fn at(window: Hwnd) -> Option<Self> {
        Self::at(window)
    }

    fn settle(&self) {}

    fn window(&self) -> Hwnd {
        Self::window(self)
    }

    fn question(&self) -> Option<Question> {
        Self::question(self)
    }
}

/// The tests take turns at their dialogs: ones that are open side by side slow each other down, until one takes longer
/// to answer than Glint waits for it.
static TURNS: Mutex<()> = Mutex::new(());

/// Has `program` show a dialog on a desktop that nobody sees, and `user` use it from another thread. Gives what
/// `program` does.
fn staged<D: Staged, T: Send>(program: impl FnOnce() -> T + Send, user: impl FnOnce(D) + Send) -> T {
    let _turn = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::scope(|threads| {
        let program = threads.spawn(|| {
            let unseen = leave_the_screen();
            threads.spawn(move || {
                unseen.join();
                let dialog = wait("the dialog", || {
                    let mut found = None;
                    each_top_level(|window| {
                        found = D::at(window);
                        match found {
                            Some(_) => ControlFlow::Break(()),
                            None => ControlFlow::Continue(()),
                        }
                    });
                    found
                });
                dialog.settle();
                // A test that fails closes its dialog, whose program waits for that.
                if let Err(failed) = catch_unwind(AssertUnwindSafe(|| user(dialog))) {
                    close(&dialog);
                    resume_unwind(failed);
                }
            });
            program()
        });
        match program.join() {
            Ok(done) => done,
            Err(failed) => resume_unwind(failed),
        }
    })
}

/// Has `program` show an Open, Save As or folder dialog on a desktop that nobody sees, and `user` use it from another
/// thread. Gives what `program` does.
///
/// # Panics
///
/// When no dialog comes, or either of the two panics.
pub fn used<T: Send>(program: impl FnOnce() -> T + Send, user: impl FnOnce(FileDialog) + Send) -> T {
    staged(program, user)
}

/// Closes `dialog` without an answer, and first what it says in a box in front of it, which keeps it from closing.
fn close(dialog: &impl Staged) {
    let since = Instant::now();
    while dialog.window().is_window() && since.elapsed() < SOON {
        // These fail only for a window that has gone. A box that only says something may have no Cancel.
        if let Some(said) = dialog.question() {
            let _ = press_button(said.window(), IDCANCEL.0);
            let _ = press_button(said.window(), IDOK.0);
        }
        let _ = press_button(dialog.window(), IDCANCEL.0);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// How `dialog` shows a name ([`shown_as`]), told by the one its program gave it, which has an extension and is still
/// in its box.
///
/// # Panics
///
/// When the dialog has gone, or its program doesn't answer.
pub fn shown_by(dialog: &FileDialog) -> impl Fn(&str) -> String + use<> {
    shown_as(&dialog.name().expect("the name its program gave"))
}

/// How a dialog shows a name, told by what it shows (`given`) of one that its program gave it with an extension:
/// without the extension on a PC that hides those of the types it knows, as Windows does unless told not to.
pub fn shown_as(given: &OsStr) -> impl Fn(&str) -> String + use<> {
    let hides = Path::new(given).extension().is_none();
    move |name| {
        let stem = Path::new(name).file_stem().filter(|_| hides);
        stem.and_then(|stem| stem.to_str()).unwrap_or(name).to_owned()
    }
}

/// Shows the dialog for `pick` in `folder`, titled "A test of Glint", has `user` use it, and gives what it answered its
/// program.
///
/// # Panics
///
/// As [`used`], and when Windows can't show the dialog.
pub fn answered(pick: Pick<'_>, folder: &Path, user: impl FnOnce(FileDialog) + Send) -> Vec<PathBuf> {
    let picker = Picker {
        pick,
        title: Some("A test of Glint"),
        folder: Some(folder),
        owner: None,
    };
    used(|| picker.show().expect("Windows shows the dialog"), user)
}

/// Runs `test`, one of this program's tests that run only when asked for, in a process of its own that is started on
/// a desktop that nobody sees: what it shows is there, and so are the dialogs of the processes that it starts. For
/// such a process Windows reads a dialog there as it reads one on the screen. For a thread that only moved there
/// ([`staged`]) it reads the tree in a dialog through an older interface, which says other things.
///
/// # Panics
///
/// When the process can't be started, takes too long, or its test fails: with what it printed.
#[cfg(test)]
pub(super) fn unseen(test: &str) {
    use crate::job_objects::Job;
    use crate::text::wide;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
        WaitForSingleObject,
    };

    /// How long the process has, in milliseconds: its test shows a dozen dialogs or two.
    const WITHIN: u32 = 120_000;
    let mut desktop = wide(leave_the_screen().name());
    let printed = std::env::temp_dir().join(format!("glint-file-dialog-printed-{}", std::process::id()));
    let file = std::fs::File::create(&printed).expect("a file for what the process prints");
    let prints = HANDLE(file.as_raw_handle());
    // SAFETY: the handle of the file made above, which is open until the process has ended.
    unsafe { SetHandleInformation(prints, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }.expect("a handle to pass on");
    let program = std::env::current_exe().expect("the tests' own program");
    let mut line = wide(format!("\"{}\" --exact --ignored {test}", program.display()));
    let startup = STARTUPINFOW {
        cb: size_u32::<STARTUPINFOW>(),
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        dwFlags: STARTF_USESTDHANDLES,
        hStdOutput: prints,
        hStdError: prints,
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: the command line and the desktop's name are buffers of their own that end in a zero, `startup` has its
    // size set and `started` is a local that the call fills; all outlive the call. The process gets those handles of
    // this one that can be passed on, which is how it prints into the file.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &raw const startup,
            &raw mut started,
        )
    }
    .expect("the process starts");
    // SAFETY: the call above gave this caller both handles, which nothing else owns or closes.
    let (_thread, process) = unsafe {
        (
            OwnedHandle::from_raw_handle(started.hThread.0),
            OwnedHandle::from_raw_handle(started.hProcess.0),
        )
    };
    // One that takes too long is ended with the processes it started, whose dialogs would keep them for good.
    let job = Job::ending().expect("a job");
    job.assign(&process).expect("the process is put in the job");
    let running = HANDLE(process.as_raw_handle());
    // SAFETY: the handle of the process started above, which is open.
    let ended = unsafe { WaitForSingleObject(running, WITHIN) } == WAIT_OBJECT_0;
    let mut code = u32::MAX;
    // SAFETY: the same handle, and a number that the call fills. It stays as it is where Windows can't say, which is
    // no zero either.
    let _ = unsafe { GetExitCodeProcess(running, &raw mut code) };
    drop(job);
    drop(file);
    let said = std::fs::read(&printed).unwrap_or_default();
    // It fails only where the file was never made.
    let _ = std::fs::remove_file(&printed);
    let said = String::from_utf8_lossy(&said);
    assert!(ended, "{test} takes too long in its process:\n{said}");
    assert!(code == 0, "{test} failed in its process ({code}):\n{said}");
}

/// The variable that tells the tests' own program, started as another process, which dialog to show
/// ([`Browse::answered_elsewhere`]).
#[cfg(test)]
const SHOWS: &str = "GLINT_TEST_SHOWS";

/// What the process does that [`Browse::answered_elsewhere`] starts: it shows the dialog it was asked for, and writes
/// down its answer. Nothing in a process that was started for anything else.
///
/// # Panics
///
/// When it wasn't asked as that one asks, or can't do it.
#[cfg(test)]
pub(super) fn show_as_asked() {
    let Ok(asked) = std::env::var(SHOWS) else {
        return;
    };
    let asked: Vec<&str> = asked.splitn(5, '|').collect();
    let [newer, with_box, from, answer, root] = asked[..] else {
        panic!("{asked:?} is not what the tests ask with");
    };
    let browse = Browse {
        newer: newer == "true",
        with_box: with_box == "true",
        from: match from {
            "desktop" => From::Desktop,
            "this pc" => From::ThisPc,
            _ => From::Folder(Path::new(root)),
        },
    };
    let chosen = browse.show();
    let chosen = chosen
        .as_deref()
        .map(|chosen| chosen.to_str().expect("a path in Unicode"));
    std::fs::write(answer, chosen.unwrap_or_default()).expect("the answer is written down");
}

/// Where the tree of a [`Browse`] begins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From<'a> {
    /// At the desktop, as it does where a program says nothing.
    #[default]
    Desktop,
    /// At This PC.
    ThisPc,
    /// At this folder.
    Folder(&'a Path),
}

/// The Browse For Folder dialog that a program asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Browse<'a> {
    /// It is of the newer make, which can be made larger and has a button for a new folder.
    pub newer: bool,
    /// It shows the box that a folder is named in.
    pub with_box: bool,
    /// Where its tree begins.
    pub from: From<'a>,
}

impl Browse<'_> {
    /// Shows the dialog, with "A test of Glint" over its tree, has `user` use it, and gives the folder it answered its
    /// program with. `None` when it was cancelled.
    ///
    /// # Panics
    ///
    /// When no dialog comes, or `user` panics.
    pub fn answered(self, user: impl FnOnce(TreeDialog) + Send) -> Option<PathBuf> {
        self.shown(user)
    }

    /// [`Self::answered`], where `user` finds the dialog as something else than what Glint takes it for.
    pub(super) fn shown<D: Staged>(self, user: impl FnOnce(D) + Send) -> Option<PathBuf> {
        staged(|| self.show(), user)
    }

    /// [`Self::answered`], where the dialog is another process's, as is every dialog that Glint stands in for. That
    /// process shows it on the desktop that this one was started on: the screen, unless [`unseen`] runs the test.
    ///
    /// # Panics
    ///
    /// When the process can't be started or fails, when no dialog comes, or when `user` panics.
    #[cfg(test)]
    pub(super) fn answered_elsewhere(self, user: impl FnOnce(TreeDialog)) -> Option<PathBuf> {
        use std::os::windows::process::CommandExt as _;
        use std::process::{Child, Command, Stdio};

        /// The process that shows the dialog, ended when this is dropped: a test that fails leaves the dialog open, and
        /// its process would wait for it for good.
        struct Shows(Child);

        impl Drop for Shows {
            fn drop(&mut self) {
                // These fail for a process that has ended.
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        /// The process gets no console window of its own (`CREATE_NO_WINDOW`).
        const NO_WINDOW: u32 = 0x0800_0000;
        let answer = std::env::temp_dir().join(format!("glint-file-dialog-answer-{}", std::process::id()));
        let (from, root) = match self.from {
            From::Desktop => ("desktop", Path::new("")),
            From::ThisPc => ("this pc", Path::new("")),
            From::Folder(folder) => ("folder", folder),
        };
        let asked = format!(
            "{}|{}|{from}|{}|{}",
            self.newer,
            self.with_box,
            answer.display(),
            root.display()
        );
        let program = Command::new(std::env::current_exe().expect("the tests' own program"))
            .args([
                "--exact",
                "--ignored",
                "file_dialog::tests::a_dialog_for_another_process",
            ])
            .env(SHOWS, asked)
            .stdout(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .expect("the tests' own program starts");
        let mut shows = Shows(program);
        let its = shows.0.id();
        let dialog = wait("the dialog of the other process", || {
            let mut found = None;
            each_top_level(|window| {
                found = (window.process_id() == its).then(|| TreeDialog::at(window)).flatten();
                match found {
                    Some(_) => ControlFlow::Break(()),
                    None => ControlFlow::Continue(()),
                }
            });
            found
        });
        user(dialog);
        let done = shows.0.wait().expect("the other process ends");
        assert!(done.success(), "the process that shows the dialog failed");
        let chosen = std::fs::read_to_string(&answer).expect("the answer of the other process");
        std::fs::remove_file(&answer).expect("its answer is deleted");
        (!chosen.is_empty()).then(|| PathBuf::from(chosen))
    }

    /// Shows the dialog, as a program does, and waits for its answer.
    ///
    /// # Panics
    ///
    /// When Windows can't show it.
    fn show(self) -> Option<PathBuf> {
        // A dialog of the newer make needs OLE on its thread.
        crate::com::ole().expect("OLE");
        let root = match self.from {
            From::Desktop => None,
            From::ThisPc => {
                // SAFETY: a known folder's id, no flags and no token. The call gives an ID list for the caller to free.
                let this_pc = unsafe { SHGetKnownFolderIDList(&FOLDERID_ComputerFolder, 0, None) }.expect("This PC");
                // SAFETY: the ID list that the call above allocated.
                Some(unsafe { IdList::from_raw(this_pc) }.expect("its ID list"))
            }
            From::Folder(folder) => Some(IdList::from_path(folder).expect("the folder's ID list")),
        };
        let words = HSTRING::from("A test of Glint");
        let mut name = [0u16; 260];
        let mut flags = BIF_RETURNONLYFSDIRS;
        if self.newer {
            flags |= BIF_NEWDIALOGSTYLE;
        }
        if self.with_box {
            flags |= BIF_EDITBOX;
        }
        let asked = BROWSEINFOW {
            hwndOwner: HWND::default(),
            pidlRoot: root
                .as_ref()
                .map_or(std::ptr::null_mut(), |root| root.as_ptr().cast_mut()),
            pszDisplayName: PWSTR(name.as_mut_ptr()),
            lpszTitle: PCWSTR(words.as_ptr()),
            ulFlags: flags,
            lpfn: None,
            lParam: LPARAM(0),
            iImage: 0,
        };
        // SAFETY: what `asked` points to lives until the call returns: the root, which the dialog only reads, the words
        // and room for a name of `MAX_PATH` units. It gives null, or an ID list for the caller to free.
        let chosen = unsafe { IdList::from_raw(SHBrowseForFolderW(&raw const asked)) }?;
        chosen.path()
    }
}

impl Staged for OldDialog {
    fn at(window: Hwnd) -> Option<Self> {
        Self::at(window)
    }

    fn settle(&self) {
        // Its list of files comes a moment after it is seen.
        wait("its files", || self.takes_several());
    }

    fn window(&self) -> Hwnd {
        Self::window(self)
    }

    fn question(&self) -> Option<Question> {
        Self::question(self)
    }
}

/// The Open or Save As dialog of the look from before Vista that a program asks for, with the kinds Text, Pictures and
/// All. Its program listens in on it, which is what gives it that look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one thing that a program asks of it"
)]
pub struct Old<'a> {
    /// It asks where to save, and before it replaces a file.
    pub save: bool,
    /// It takes more than one file.
    pub several: bool,
    /// Its program has controls of its own in it: a box to tick, a list of two lines after "&Encoding:", a field that
    /// holds "typed", the options "&Windows", which is on, and "&Unix" in a frame called "Line ends", a button, a line
    /// and a scroll bar.
    pub with_controls: bool,
    /// It has Windows' box that opens a file read-only.
    pub read_only_box: bool,
    /// It is the dialog that is older still, with its files and its folders in two lists.
    pub older_still: bool,
    /// The extension that its program has it give a name without one.
    pub extension: Option<&'a str>,
    /// The name in its box.
    pub name: &'a str,
}

/// What a program got from its [`Old`] dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Got {
    /// The files chosen. None when it was cancelled.
    pub files: Vec<PathBuf>,
    /// Windows' box that opens a file read-only was ticked.
    pub read_only: bool,
}

/// The number of the list among the controls of an [`Old`] dialog's program.
const OWN_LIST: u16 = 2003;
/// The number of the option that is on.
const OWN_OPTION: u16 = 2006;

/// The part of a dialog that its program lays out, as the template Windows makes it from: what
/// [`Old::with_controls`] says, in that order.
fn own_part() -> Vec<u32> {
    /// The classes Windows has a number for.
    const BUTTON: u16 = 0x80;
    const EDIT: u16 = 0x81;
    const STATIC: u16 = 0x82;
    const SCROLL_BAR: u16 = 0x84;
    const COMBO_BOX: u16 = 0x85;
    /// How many controls there are.
    const CONTROLS: u16 = 10;
    // Each with its style, class, number, text and place. All are children that are seen (`WS_CHILD | WS_VISIBLE`).
    let controls: [(u32, u16, u16, &str, [i16; 4]); CONTROLS as usize] = [
        // `BS_AUTOCHECKBOX | WS_TABSTOP`
        (0x5001_0003, BUTTON, 2001, "Open as a &copy", [5, 2, 90, 12]),
        (0x5000_0000, STATIC, 2002, "&Encoding:", [5, 18, 40, 10]),
        // `CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP`
        (0x5021_0003, COMBO_BOX, OWN_LIST, "", [50, 16, 80, 60]),
        // `ES_AUTOHSCROLL | WS_BORDER | WS_TABSTOP`
        (0x5081_0080, EDIT, 2004, "typed", [140, 16, 60, 12]),
        // `BS_GROUPBOX`
        (0x5000_0007, BUTTON, 2005, "Line ends", [5, 30, 100, 22]),
        // `BS_AUTORADIOBUTTON | WS_GROUP | WS_TABSTOP`, and the same without the last two.
        (0x5003_0009, BUTTON, OWN_OPTION, "&Windows", [10, 38, 44, 12]),
        (0x5000_0009, BUTTON, 2007, "&Unix", [56, 38, 44, 12]),
        // `WS_TABSTOP`
        (0x5001_0000, BUTTON, 2008, "&More", [110, 34, 40, 14]),
        // `SS_ETCHEDHORZ`
        (0x5000_0010, STATIC, 2009, "", [5, 56, 200, 1]),
        (0x5000_0000, SCROLL_BAR, 2010, "", [155, 36, 50, 10]),
    ];
    let mut bytes: Vec<u8> = Vec::new();
    let word = |bytes: &mut Vec<u8>, value: u16| bytes.extend_from_slice(&value.to_le_bytes());
    let long = |bytes: &mut Vec<u8>, value: u32| bytes.extend_from_slice(&value.to_le_bytes());
    let place = |bytes: &mut Vec<u8>, place: [i16; 4]| {
        for side in place {
            bytes.extend_from_slice(&side.to_le_bytes());
        }
    };
    // The part itself: `WS_CHILD | WS_CLIPSIBLINGS | DS_CONTROL | DS_3DLOOK`, no more styles, how many controls, its
    // place, and no menu, class or title.
    long(&mut bytes, 0x4400_0404);
    long(&mut bytes, 0);
    word(&mut bytes, CONTROLS);
    place(&mut bytes, [0, 0, 210, 60]);
    for _ in 0..3 {
        word(&mut bytes, 0);
    }
    for (style, class, id, text, at) in controls {
        // Each begins where a `u32` can.
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        long(&mut bytes, style);
        long(&mut bytes, 0);
        place(&mut bytes, at);
        word(&mut bytes, id);
        // A class by its number, the text with its zero, and nothing for the control to be made with.
        word(&mut bytes, 0xFFFF);
        word(&mut bytes, class);
        for unit in text.encode_utf16().chain([0]) {
            word(&mut bytes, unit);
        }
        word(&mut bytes, 0);
    }
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    let (fours, _) = bytes.as_chunks::<4>();
    fours.iter().map(|four| u32::from_le_bytes(*four)).collect()
}

/// Listens in on an [`Old`] dialog, as its program does: once its own part is made, it fills the list there and turns an
/// option on.
extern "system" fn listen(part: HWND, message: u32, _: WPARAM, _: LPARAM) -> usize {
    if message == WM_INITDIALOG {
        let send = |control: u16, message: u32, wparam: usize, lparam: isize| {
            // SAFETY: Windows checks the handle and the number, and the messages below carry numbers, or a text that
            // ends in a zero and lives as long as the program.
            unsafe { SendDlgItemMessageW(part, i32::from(control), message, WPARAM(wparam), LPARAM(lparam)) };
        };
        for line in [w!("UTF-8"), w!("UTF-16")] {
            send(OWN_LIST, CB_ADDSTRING, 0, line.as_ptr() as isize);
        }
        send(OWN_LIST, CB_SETCURSEL, 0, 0);
        send(OWN_OPTION, BM_SETCHECK, 1, 0);
    }
    0
}

impl Old<'_> {
    /// Shows the dialog in `folder`, titled "A test of Glint", has `user` use it, and gives what it answered its program.
    ///
    /// # Panics
    ///
    /// When no dialog comes, or `user` panics.
    pub fn answered(self, folder: &Path, user: impl FnOnce(OldDialog) + Send) -> Got {
        self.shown(folder, user)
    }

    /// [`Self::answered`], where `user` finds the dialog as something else than what Glint takes it for.
    pub(super) fn shown<D: Staged>(self, folder: &Path, user: impl FnOnce(D) + Send) -> Got {
        staged(|| self.show(folder), user)
    }

    /// Shows the dialog, as a program does, and waits for its answer.
    fn show(self, folder: &Path) -> Got {
        /// The room for the answer, in units.
        const ROOM: u32 = 32_768;
        let kinds: Vec<u16> = "Text (*.txt)\0*.txt\0Pictures (*.png;*.gif)\0*.png;*.gif\0All (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let mut answer = vec![0u16; ROOM as usize];
        for (room, unit) in answer.iter_mut().zip(self.name.encode_utf16()) {
            *room = unit;
        }
        let folder = HSTRING::from(folder);
        let extension = self.extension.map(HSTRING::from);
        let part = own_part();
        // A program that listens in gets the older look, and so does one with a part of its own.
        let mut flags = OFN_NOCHANGEDIR | OFN_ENABLEHOOK;
        let set = [
            (!self.older_still, OFN_EXPLORER),
            (self.with_controls, OFN_ENABLETEMPLATEHANDLE),
            (self.several, OFN_ALLOWMULTISELECT),
            (!self.read_only_box, OFN_HIDEREADONLY),
            (self.save, OFN_OVERWRITEPROMPT),
            (!self.save, OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST),
        ];
        for (_, flag) in set.into_iter().filter(|(set, _)| *set) {
            flags |= flag;
        }
        let mut asked = OPENFILENAMEW {
            lStructSize: size_u32::<OPENFILENAMEW>(),
            // The template itself stands for a handle to it.
            hInstance: HINSTANCE(if self.with_controls {
                part.as_ptr().cast_mut().cast()
            } else {
                std::ptr::null_mut()
            }),
            lpstrFilter: PCWSTR(kinds.as_ptr()),
            nFilterIndex: 1,
            lpstrFile: PWSTR(answer.as_mut_ptr()),
            nMaxFile: ROOM,
            lpstrInitialDir: PCWSTR(folder.as_ptr()),
            lpstrTitle: w!("A test of Glint"),
            Flags: flags,
            lpstrDefExt: extension
                .as_ref()
                .map_or(PCWSTR::null(), |extension| PCWSTR(extension.as_ptr())),
            lpfnHook: Some(listen),
            ..Default::default()
        };
        // SAFETY: what `asked` points to lives until the call returns: the kinds, the folder, the title, the extension
        // and the template, which the dialog only reads, and room for an answer of `ROOM` units.
        let answered = unsafe {
            if self.save {
                GetSaveFileNameW(&raw mut asked)
            } else {
                GetOpenFileNameW(&raw mut asked)
            }
        };
        if !answered.as_bool() {
            return Got::default();
        }
        // One file is a whole path. Several are their folder and then their names, with a zero after each.
        let parts: Vec<PathBuf> = answer
            .split(|unit| *unit == 0)
            .take_while(|part| !part.is_empty())
            .map(|part| PathBuf::from(OsString::from_wide(part)))
            .collect();
        let files = match &parts[..] {
            [folder, names @ ..] if !names.is_empty() => names.iter().map(|name| folder.join(name)).collect(),
            _ => parts,
        };
        Got {
            files,
            read_only: asked.Flags.0 & OFN_READONLY.0 != 0,
        }
    }
}
