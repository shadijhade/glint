//! Windows' copy engine (`IFileOperation`), which copies, moves, renames and deletes items with File Explorer's
//! progress window, questions and Recycle Bin, and reports where each item went.

mod report;
mod sink;

use super::ShellItem;
use crate::error::{CallError, Named};
use crate::window::Hwnd;
use report::Report;
pub use report::{Phase, Progress, Watch};
use sink::Track;
use std::ffi::OsStr;
use std::ops::BitOr;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{
    COPYENGINE_E_USER_CANCELLED, FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NOCONFIRMATION,
    FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FileOperation,
    IFileOperation, IFileOperationProgressSink, IOperationsProgressDialog,
};
use windows::core::{BOOL, ComObject, HRESULT, HSTRING, PCWSTR};

/// Each operation goes without a sink of its own, as the engine reports every one to the batch's sink.
const NO_SINK: Option<&IFileOperationProgressSink> = None;

/// A set of the `FOF_` and `FOFX_` flags, which say how the engine goes about a whole batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(FILEOPERATION_FLAGS);

impl Flags {
    /// The engine's defaults.
    pub const NONE: Self = Self(FILEOPERATION_FLAGS(0));
    /// What is done can be undone, and what is deleted goes to the Recycle Bin (`FOF_ALLOWUNDO`).
    pub const ALLOW_UNDO: Self = Self(FOF_ALLOWUNDO);
    /// Every question is answered yes (`FOF_NOCONFIRMATION`).
    pub const NO_CONFIRMATION: Self = Self(FOF_NOCONFIRMATION);
    /// Folders are made without asking (`FOF_NOCONFIRMMKDIR`).
    pub const NO_CONFIRM_MKDIR: Self = Self(FOF_NOCONFIRMMKDIR);
    /// An item whose name is taken where it goes gets a new one, such as "name - Copy" (`FOF_RENAMEONCOLLISION`).
    pub const RENAME_ON_COLLISION: Self = Self(FOF_RENAMEONCOLLISION);
    /// A web page doesn't go along with the folder of its files, nor the folder with the page
    /// (`FOF_NO_CONNECTED_ELEMENTS`).
    pub const NO_CONNECTED_ELEMENTS: Self = Self(FOF_NO_CONNECTED_ELEMENTS);
    /// The engine warns before it deletes for good an item that can't go to the Recycle Bin (`FOF_WANTNUKEWARNING`).
    pub const WANT_NUKE_WARNING: Self = Self(FOF_WANTNUKEWARNING);
    /// What is deleted goes to the Recycle Bin (`FOFX_RECYCLEONDELETE`).
    pub const RECYCLE_ON_DELETE: Self = Self(FOFX_RECYCLEONDELETE);
}

impl BitOr for Flags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// What the engine did with a batch.
#[derive(Debug)]
pub struct Outcome {
    /// False when the person cancelled in one of the engine's windows or skipped an item. What was done before stays
    /// done.
    pub completed: bool,
    /// Whether the person cancelled, which leaves the rest of the items where they were. A skipped item doesn't.
    pub cancelled: bool,
    /// What became of each item the engine reported on, which includes the items inside folders.
    pub done: Vec<Done>,
}

/// What became of an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The item's path before the operation, in the file system or on a phone or a camera.
    pub from: PathBuf,
    /// Where the item is now, as the copy, the item moved or renamed, or its entry in the Recycle Bin by its shell
    /// parsing name. `None` when it is gone for good or was skipped.
    pub to: Option<PathBuf>,
}

/// Hears of each item that a batch copies or moves, and of each in the folders among them ([`CopyEngine::followed_by`]). What is
/// in a folder that only takes another place on its volume goes with it, and isn't told of. The engine calls these on the thread
/// that performs the batch, and stands still until they return.
pub trait Follow: Send {
    /// The item at `from` is about to go to `to`, where it can have another name in the end.
    fn goes(&mut self, from: &Path, to: &Path);

    /// The item that was at `from` is at `to` now.
    fn went(&mut self, from: &Path, to: &Path);
}

/// A batch of operations for the copy engine, which [`CopyEngine::perform`] does in order.
///
/// The engine shows windows and asks questions, so the thread that uses it should be in a single-threaded apartment.
pub struct CopyEngine {
    engine: IFileOperation,
    owner: Option<Hwnd>,
    track: ComObject<Track>,
    /// The engine's number for the sink, to take it off again.
    cookie: u32,
}

impl std::fmt::Debug for CopyEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopyEngine")
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

impl CopyEngine {
    /// An engine with nothing queued, whose windows belong to `owner`.
    ///
    /// # Errors
    ///
    /// When COM isn't set up on this thread, or the engine refuses the owner or the progress sink.
    pub fn new(owner: Option<Hwnd>) -> Result<Self, CallError> {
        // SAFETY: a class id, and no outer object.
        let engine: IFileOperation =
            unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }.named("CoCreateInstance")?;
        if let Some(owner) = owner {
            // SAFETY: a method of the engine just made. Windows checks the handle when the engine uses it.
            unsafe { engine.SetOwnerWindow(owner.get()) }.named("IFileOperation::SetOwnerWindow")?;
        }
        let track = ComObject::new(Track::default());
        // SAFETY: a method of the engine just made, given the sink, which the engine keeps a reference to.
        let cookie = unsafe { engine.Advise(&*track.as_interface::<IFileOperationProgressSink>()) }
            .named("IFileOperation::Advise")?;
        Ok(Self {
            engine,
            owner,
            track,
            cookie,
        })
    }

    /// The window that the engine's windows belong to.
    #[must_use]
    pub fn owner(&self) -> Option<Hwnd> {
        self.owner
    }

    /// Tells `watch` how the batch goes, in the place of Windows' own progress window, which doesn't come up then. The
    /// engine still asks what it has to, one window for each question. Where that window would ask about all the names
    /// that are taken at once, this asks about one after the other, and also before it puts a folder into one of its name.
    ///
    /// # Errors
    ///
    /// When the engine refuses it. Windows' own window comes up then.
    pub fn watched_by(&self, watch: Box<dyn Watch>) -> Result<(), CallError> {
        let report: IOperationsProgressDialog = Report::new(watch).into();
        // SAFETY: a method of the engine, given an object that the engine keeps a reference to.
        unsafe { self.engine.SetProgressDialog(&report) }.named("IFileOperation::SetProgressDialog")
    }

    /// Tells `follower` of each item that the batch copies or moves, right before it goes and once it went.
    pub fn followed_by(&self, follower: Box<dyn Follow>) {
        self.track.tell(follower);
    }

    /// Sets how the engine goes about the whole batch.
    ///
    /// # Errors
    ///
    /// When the engine refuses the flags.
    pub fn set_flags(&self, flags: Flags) -> Result<(), CallError> {
        // SAFETY: a method of the engine, with flags by value.
        unsafe { self.engine.SetOperationFlags(flags.0) }.named("IFileOperation::SetOperationFlags")
    }

    /// Queues a copy of `item` into `folder`, under `name` or the item's own name.
    ///
    /// # Errors
    ///
    /// When the engine refuses the operation.
    pub fn copy_item(&self, item: &ShellItem, folder: &ShellItem, name: Option<&OsStr>) -> Result<(), CallError> {
        let name = name.map(HSTRING::from);
        // SAFETY: a method of the engine, with live items and a name that outlives the call, or null.
        unsafe {
            self.engine
                .CopyItem(item.get(), folder.get(), or_null(name.as_ref()), NO_SINK)
        }
        .named("IFileOperation::CopyItem")
    }

    /// Queues a move of `item` into `folder`, under `name` or the item's own name.
    ///
    /// # Errors
    ///
    /// When the engine refuses the operation.
    pub fn move_item(&self, item: &ShellItem, folder: &ShellItem, name: Option<&OsStr>) -> Result<(), CallError> {
        let name = name.map(HSTRING::from);
        // SAFETY: a method of the engine, with live items and a name that outlives the call, or null.
        unsafe {
            self.engine
                .MoveItem(item.get(), folder.get(), or_null(name.as_ref()), NO_SINK)
        }
        .named("IFileOperation::MoveItem")
    }

    /// Queues the deletion of `item`, which goes to the Recycle Bin when the flags say so.
    ///
    /// # Errors
    ///
    /// When the engine refuses the operation.
    pub fn delete_item(&self, item: &ShellItem) -> Result<(), CallError> {
        // SAFETY: a method of the engine, with a live item.
        unsafe { self.engine.DeleteItem(item.get(), NO_SINK) }.named("IFileOperation::DeleteItem")
    }

    /// Queues the renaming of `item` to `name`.
    ///
    /// # Errors
    ///
    /// When the engine refuses the operation.
    pub fn rename_item(&self, item: &ShellItem, name: &OsStr) -> Result<(), CallError> {
        // SAFETY: a method of the engine, with a live item and a name that outlives the call.
        unsafe { self.engine.RenameItem(item.get(), &HSTRING::from(name), NO_SINK) }.named("IFileOperation::RenameItem")
    }

    /// Queues a new folder called `name` in `folder`.
    ///
    /// # Errors
    ///
    /// When the engine refuses the operation.
    pub fn new_folder(&self, folder: &ShellItem, name: &OsStr) -> Result<(), CallError> {
        let (kind, no_template) = (FILE_ATTRIBUTE_DIRECTORY.0, PCWSTR::null());
        // SAFETY: a method of the engine, with a live item, a name that outlives the call and no template.
        unsafe {
            self.engine
                .NewItem(folder.get(), kind, &HSTRING::from(name), no_template, NO_SINK)
        }
        .named("IFileOperation::NewItem")
    }

    /// Does the queued operations with the engine's progress window, if nothing watches it, and its questions, and says
    /// what became of each item.
    /// The calling thread waits in the engine's message loop until the batch is done.
    ///
    /// # Errors
    ///
    /// When the engine fails. A cancel or a skipped item isn't an error, as the outcome says the batch wasn't
    /// completed.
    pub fn perform(self) -> Result<Outcome, CallError> {
        // SAFETY: a method of the engine, without arguments.
        let (completed, cancelled) = match unsafe { self.engine.PerformOperations() } {
            // SAFETY: a method of the engine, without arguments.
            Ok(()) => (finished(unsafe { self.engine.GetAnyOperationsAborted() }), false),
            Err(error) if cancelled(error.code()) => (false, true),
            Err(error) => return Err(error).named("IFileOperation::PerformOperations"),
        };
        Ok(Outcome {
            completed,
            cancelled,
            done: self.track.take_done(),
        })
    }
}

impl Drop for CopyEngine {
    fn drop(&mut self) {
        // A sink the engine won't let go of goes with the engine, which is released right after this.
        // SAFETY: a method of the engine, with the number it gave for the sink.
        let _ = unsafe { self.engine.Unadvise(self.cookie) };
    }
}

/// Whether a batch that `PerformOperations` accepted finished: it did unless the person aborted it. A failed question
/// about that counts as unfinished, as the batch may have stopped partway.
fn finished(aborted: windows::core::Result<BOOL>) -> bool {
    aborted.is_ok_and(|aborted| !aborted.as_bool())
}

/// Whether `code` is how the engine says the person cancelled: in a question it asked (`ERROR_CANCELLED`), or in its
/// progress window (`COPYENGINE_E_USER_CANCELLED`).
fn cancelled(code: HRESULT) -> bool {
    code == ERROR_CANCELLED.to_hresult() || code == COPYENGINE_E_USER_CANCELLED
}

/// A name as the engine takes it, null for none, which keeps the item's own name.
fn or_null(name: Option<&HSTRING>) -> PCWSTR {
    name.map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use crate::shell::device::stage::StagedDevice;
    use std::collections::HashSet;
    use std::ffi::OsString;
    use std::path::Path;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::thread::ThreadId;
    use windows::Win32::Foundation::E_FAIL;

    #[test]
    fn flags_combine_as_windows_reads_them() {
        let flags = Flags::ALLOW_UNDO | Flags::RECYCLE_ON_DELETE | Flags::NONE;
        assert_eq!(flags.0, FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE);
        assert_eq!(Flags::default(), Flags::NONE);
    }

    #[test]
    fn a_failed_abort_check_is_not_a_finished_batch() {
        assert!(finished(Ok(BOOL(0))), "nothing aborted it");
        assert!(!finished(Ok(BOOL(1))), "the person aborted it");
        assert!(!finished(Err(E_FAIL.into())), "the check failed, so it may have");
    }

    #[test]
    fn only_a_cancel_counts_as_one() {
        assert!(cancelled(ERROR_CANCELLED.to_hresult()));
        assert!(cancelled(COPYENGINE_E_USER_CANCELLED));
        assert!(!cancelled(E_FAIL));
    }

    #[test]
    fn a_name_is_passed_whole_and_none_is_null() {
        let name = HSTRING::from("c.txt");
        // SAFETY: the pointer is into `name`, which lives through the read.
        let passed = unsafe { or_null(Some(&name)).to_string() };
        assert_eq!(passed.ok().as_deref(), Some("c.txt"));
        assert!(or_null(None).is_null());
    }

    #[test]
    fn the_engine_says_where_each_item_went() {
        let _alone = alone();
        let _apartment = Sta::enter().expect("a test thread enters an apartment");
        let folder = Scratch::new();
        let into = folder.0.join("into");
        let (a, b, c) = (folder.0.join("a.txt"), folder.0.join("b.txt"), folder.0.join("c.txt"));
        std::fs::create_dir(&into).expect("a folder to copy into");
        for file in [&a, &b, &c] {
            std::fs::write(file, "text").expect("a file");
        }
        let item = |path: &Path| ShellItem::from_path(path).expect("a shell item");

        let engine = CopyEngine::new(None).expect("an engine");
        engine
            .set_flags(Flags::NO_CONFIRMATION | Flags::NO_CONFIRM_MKDIR)
            .expect("the flags");
        engine
            .copy_item(&item(&a), &item(&into), Some(OsStr::new("copy.txt")))
            .expect("a copy");
        engine.move_item(&item(&b), &item(&into), None).expect("a move");
        engine
            .rename_item(&item(&c), OsStr::new("renamed.txt"))
            .expect("a rename");
        let mut outcome = engine.perform().expect("the engine does the batch");
        outcome.done.sort_by(|one, other| one.from.cmp(&other.from));
        assert!(outcome.completed);
        let went = |from: &Path, to: PathBuf| Done {
            from: from.to_path_buf(),
            to: Some(to),
        };
        assert_eq!(
            outcome.done,
            [
                went(&a, into.join("copy.txt")),
                went(&b, into.join("b.txt")),
                went(&c, folder.0.join("renamed.txt")),
            ]
        );

        let engine = CopyEngine::new(None).expect("an engine");
        engine.set_flags(Flags::NO_CONFIRMATION).expect("the flags");
        engine.delete_item(&item(&a)).expect("a deletion");
        let outcome = engine.perform().expect("the engine does the batch");
        assert_eq!(
            outcome.done,
            [Done {
                from: a.clone(),
                to: None
            }]
        );
        assert!(!a.exists());
        assert!(ShellItem::from_path(&a).is_err(), "nothing is there to make an item of");
    }

    /// Held by each test that has an engine at work: Windows shows its own window for one that nothing watches, and another
    /// test looks whether there is any.
    fn alone() -> MutexGuard<'static, ()> {
        static ENGINE: Mutex<()> = Mutex::new(());
        ENGINE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a watched batch said, and on which threads.
    #[derive(Default)]
    struct Heard {
        phases: Vec<Phase>,
        progress: Vec<Progress>,
        names: Vec<OsString>,
        threads: HashSet<ThreadId>,
        /// The windows of Windows' own that were there while it went on.
        windows: HashSet<OsString>,
    }

    /// Keeps what a batch says, and stops it once it has come to so many items.
    struct Listener {
        heard: Arc<Mutex<Heard>>,
        stops_at: usize,
    }

    impl Listener {
        fn heard(&self) -> MutexGuard<'_, Heard> {
            let mut heard = self.heard.lock().expect("no test panicked with it");
            heard.threads.insert(std::thread::current().id());
            heard
        }
    }

    impl Watch for Listener {
        fn enters(&self, phase: Phase) {
            self.heard().phases.push(phase);
        }
        fn is_at(&self, progress: Progress) {
            let windows = operation_windows();
            let mut heard = self.heard();
            heard.progress.push(progress);
            heard.windows.extend(windows);
        }
        fn comes_to(&self, name: OsString) {
            self.heard().names.push(name);
        }
        fn goes_on(&self) -> bool {
            self.heard().names.len() < self.stops_at
        }
    }

    /// The classes of this process's windows that Windows shows the progress of a batch in.
    fn operation_windows() -> Vec<OsString> {
        let mut found = Vec::new();
        crate::window::each_top_level(|window| {
            let class = window.class_name();
            if window.process_id() == std::process::id() && class == "OperationStatusWindow" {
                found.push(class);
            }
            std::ops::ControlFlow::Continue(())
        });
        found
    }

    /// Copies `count` files of `size` bytes with a listener that stops the batch once it has come to `stops_at` items.
    fn watched_copy(folder: &Scratch, count: usize, size: usize, stops_at: usize) -> (Outcome, Heard) {
        let into = folder.0.join("into");
        std::fs::create_dir(&into).expect("a folder to copy into");
        let item = |path: &Path| ShellItem::from_path(path).expect("a shell item");
        let engine = CopyEngine::new(None).expect("an engine");
        engine.set_flags(Flags::NO_CONFIRM_MKDIR).expect("the flags");
        for number in 0..count {
            let file = folder.0.join(format!("{number}.txt"));
            std::fs::write(&file, vec![b'g'; size]).expect("a file");
            engine.copy_item(&item(&file), &item(&into), None).expect("a copy");
        }
        let heard = Arc::new(Mutex::new(Heard::default()));
        let listener = Listener {
            heard: heard.clone(),
            stops_at,
        };
        engine.watched_by(Box::new(listener)).expect("the engine takes it");
        let outcome = engine.perform().expect("the engine does the batch");
        let heard = std::mem::take(&mut *heard.lock().expect("no test panicked with it"));
        (outcome, heard)
    }

    #[test]
    fn a_watched_batch_tells_how_far_it_is_and_shows_no_window() {
        let _alone = alone();
        let _apartment = Sta::enter().expect("a test thread enters an apartment");
        let folder = Scratch::of("watched");
        let (outcome, heard) = watched_copy(&folder, 5, 3000, usize::MAX);
        assert!(outcome.completed);
        assert_eq!(outcome.done.len(), 5);
        assert_eq!(heard.phases, [Phase::Counting, Phase::Working]);
        assert_eq!(heard.names, ["0.txt", "1.txt", "2.txt", "3.txt", "4.txt"]);
        let last = heard.progress.last().copied().expect("it said how far it is");
        assert_eq!((last.bytes, last.items), ((15_000, 15_000), (5, 5)));
        assert_eq!(last.points.0, last.points.1, "all of it is done: {last:?}");
        assert!(last.points.1 > 0);
        let steps = heard.progress.windows(2);
        assert!(
            steps.into_iter().all(|step| step[0].points.0 <= step[1].points.0),
            "it never goes back: {:?}",
            heard.progress
        );
        // A watch can hold the batch only from the thread that does it.
        assert_eq!(heard.threads, HashSet::from([std::thread::current().id()]));
        assert!(heard.windows.is_empty(), "{:?}", heard.windows);
    }

    #[test]
    fn a_watched_batch_stops_when_it_is_not_to_go_on() {
        let _alone = alone();
        let _apartment = Sta::enter().expect("a test thread enters an apartment");
        let folder = Scratch::of("stopped");
        let (outcome, heard) = watched_copy(&folder, 5, 3000, 3);
        assert!(!outcome.completed && outcome.cancelled);
        assert_eq!(heard.names.len(), 3, "{:?}", heard.names);
        let there = |number: &usize| folder.0.join("into").join(format!("{number}.txt")).exists();
        assert_eq!(
            (0..5).filter(there).collect::<Vec<_>>(),
            [0, 1],
            "what was copied stays"
        );
        assert!((0..5).all(|number| folder.0.join(format!("{number}.txt")).exists()));
    }

    /// What was told of an item.
    #[derive(Debug, PartialEq)]
    struct Told {
        from: PathBuf,
        to: PathBuf,
        /// Whether it is only about to go.
        goes: bool,
        /// Whether something is there then.
        is_there: bool,
    }

    /// Keeps what it hears of each item.
    struct Follower(Arc<Mutex<Vec<Told>>>);

    impl Follower {
        fn hears(&self, from: &Path, to: &Path, goes: bool) {
            let mut heard = self.0.lock().expect("no test panicked with it");
            heard.push(Told {
                from: from.into(),
                to: to.into(),
                goes,
                is_there: to.exists(),
            });
        }
    }

    impl Follow for Follower {
        fn goes(&mut self, from: &Path, to: &Path) {
            self.hears(from, to, true);
        }
        fn went(&mut self, from: &Path, to: &Path) {
            self.hears(from, to, false);
        }
    }

    /// Also of what is in a folder.
    #[test]
    fn each_item_is_told_of_right_before_it_goes_and_once_it_went() {
        let _alone = alone();
        let _apartment = Sta::enter().expect("a test thread enters an apartment");
        let folder = Scratch::of("before");
        let (album, into) = (folder.0.join("album"), folder.0.join("into"));
        std::fs::create_dir_all(album.join("disc")).expect("folders to copy");
        std::fs::create_dir(&into).expect("a folder to copy into");
        let song = album.join("disc").join("song.txt");
        let (a, b) = (folder.0.join("a.txt"), folder.0.join("b.txt"));
        for file in [&song, &a, &b] {
            std::fs::write(file, "text").expect("a file");
        }
        let item = |path: &Path| ShellItem::from_path(path).expect("a shell item");
        let engine = CopyEngine::new(None).expect("an engine");
        engine.set_flags(Flags::NO_CONFIRM_MKDIR).expect("the flags");
        engine.copy_item(&item(&album), &item(&into), None).expect("a copy");
        engine
            .copy_item(&item(&a), &item(&into), Some(OsStr::new("new.txt")))
            .expect("a copy");
        engine.move_item(&item(&b), &item(&into), None).expect("a move");
        let heard = Arc::new(Mutex::new(Vec::new()));
        engine.followed_by(Box::new(Follower(heard.clone())));
        assert!(engine.perform().expect("the engine does the batch").completed);
        let expected = [
            (&album, "album"),
            (&album.join("disc"), r"album\disc"),
            (&song, r"album\disc\song.txt"),
            (&a, "new.txt"),
            (&b, "b.txt"),
        ];
        let expected: Vec<_> = expected
            .into_iter()
            .flat_map(|(from, to)| {
                [true, false].map(|goes| Told {
                    from: from.clone(),
                    to: into.join(to),
                    goes,
                    is_there: !goes,
                })
            })
            .collect();
        assert_eq!(*heard.lock().expect("no test panicked with it"), expected);
    }

    #[test]
    fn the_engine_works_on_a_device_and_says_so_by_its_paths() {
        let _alone = alone();
        let _apartment = Sta::enter().expect("a test thread enters an apartment");
        let folder = Scratch::of("device");
        let (on_it, out) = (folder.0.join("phone").join("Storage"), folder.0.join("out"));
        std::fs::create_dir_all(&on_it).expect("the device's storage");
        std::fs::create_dir(&out).expect("a folder to copy into");
        std::fs::write(on_it.join("a.txt"), "text").expect("a file on the device");
        std::fs::write(out.join("b.txt"), "text").expect("a file on the disk");
        let device = StagedDevice::plug_in("Nokia", &folder.0.join("phone"));
        let storage = device.path().join("Storage");
        let item = |path: &Path| ShellItem::from_path(path).expect("a shell item");
        let done = |queue: &dyn Fn(&CopyEngine) -> Result<(), CallError>| {
            let engine = CopyEngine::new(None).expect("an engine");
            engine.set_flags(Flags::NO_CONFIRMATION).expect("the flags");
            queue(&engine).expect("it is queued");
            let outcome = engine.perform().expect("the engine does the batch");
            assert!(outcome.completed);
            outcome.done
        };
        let went = |from: PathBuf, to: Option<PathBuf>| [Done { from, to }];

        let copied_out = done(&|engine| engine.copy_item(&item(&storage.join("a.txt")), &item(&out), None));
        assert_eq!(copied_out, went(storage.join("a.txt"), Some(out.join("a.txt"))));
        let copied_in = done(&|engine| engine.copy_item(&item(&out.join("b.txt")), &item(&storage), None));
        assert_eq!(copied_in, went(out.join("b.txt"), Some(storage.join("b.txt"))));
        done(&|engine| engine.new_folder(&item(&storage), OsStr::new("new")));
        assert!(on_it.join("new").is_dir());
        let renamed = done(&|engine| engine.rename_item(&item(&storage.join("new")), OsStr::new("old")));
        assert_eq!(renamed, went(storage.join("new"), Some(storage.join("old"))));
        let deleted = done(&|engine| engine.delete_item(&item(&storage.join("b.txt"))));
        assert_eq!(deleted, went(storage.join("b.txt"), None));
        assert!(on_it.join("old").is_dir() && !on_it.join("b.txt").exists());
    }

    /// A test's own folder, by its long path as the engine reports paths, deleted at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            Self::of("paths")
        }

        fn of(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!("glint-win-copy-engine-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("the test's folder");
            // The temp folder's path can be a short one, such as C:\Users\RUNNER~1.
            let long = std::fs::canonicalize(&path).expect("the folder exists");
            let long = long.to_str().expect("the path is Unicode");
            Self(PathBuf::from(long.trim_start_matches(r"\\?\")))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
