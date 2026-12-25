//! The copy queue: copies and moves that wait their turn, one at a time, each showing how far it is, its
//! speed and the file it's on; paused and resumed (a file half-copied waits where it is), cancelled, and
//! checked after copying when asked (each copy read back from the disk and compared with its original,
//! by BLAKE3). A name that's taken asks: replace it, skip it, or keep both (for the rest too). A move
//! within a drive is a rename; across drives, a copy whose originals go only once all of an item is
//! copied (and checked). Glint's own engine (`CopyFileEx`), for what Windows' copy dialog doesn't do;
//! Windows' own stays for every other copy.

mod add;
mod copy;
mod names;
mod plan;
mod run;
mod verify;

pub use add::queue_add;
pub(crate) use copy::{look_like, workers};
pub(crate) use names::{clear_read_only, free_name, key};
pub(crate) use plan::rename_into;

use crate::host::async_runtime::{self, JoinError};
use crate::host::{AppHandle, Event};
use crate::marks::carry::Uncarried;
use crate::remote::smb::Refusal;
use glint_model::english;
use glint_model::format::now_ms;
use glint_model::natural::natural_key;
use glint_model::num::nearest_f64;
use glint_model::paths::base_name;
use glint_win::power::Awake;
use run::run;
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Why a job couldn't be added or changed. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The path isn't a folder, so nothing can be put in it.
    #[error("{}", crate::said(english!("“{path}” isn't a folder"), &[("path", .0.as_str())]))]
    NotAFolder(String),
    /// A source is a folder that the destination is in or is.
    #[error("{}", crate::said(english!("“{path}” can't go into itself"), &[("path", .0.as_str())]))]
    IntoItself(String),
    /// A source is in the destination already, maybe by another path that leads there. Holds its name.
    #[error("{}", crate::said(english!("“{name}” is there already."), &[("name", .0.as_str())]))]
    InPlace(String),
    /// Windows' own copy asks for an administrator's rights there; the queue has no way to.
    #[error(
        "{}",
        crate::said(
            english!("This account may not change “{path}” (Windows' own copy asks for the rights it needs)"),
            &[("path", .0.as_str())]
        )
    )]
    Protected(String),
    /// A share would be moved, or something put beside it, which only its server does. Holds the server.
    #[error("{}", crate::fsx::only_on_server(.0))]
    OnlyOnServer(String),
    /// The id names no job, or the job was cleared from the list.
    #[error("{}", crate::said(english!("That job isn't in the queue any more"), &[]))]
    NoJob,
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// Windows couldn't sign in to a share.
    #[error(transparent)]
    Share(#[from] Refusal),
}

/// Why a file wasn't copied or checked.
#[derive(Debug, thiserror::Error)]
enum FileError {
    /// The job was cancelled.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// Windows couldn't copy the file.
    #[error("{}", crate::fsx::file_error(.0))]
    Copy(#[source] io::Error),
    /// The file or its copy couldn't be read for the check.
    #[error("{}", crate::fsx::words(.0))]
    Check(#[from] io::Error),
    #[error("{}", crate::said(english!("Out of memory"), &[]))]
    OutOfMemory,
}

/// What went wrong with one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The item's path, as the window shows it.
    pub path: String,
    /// Whether the item went.
    pub kind: FailureKind,
    /// What went wrong, as a sentence.
    pub error: String,
}

/// Whether an item among a job's failures went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// It wasn't copied or moved, or its copy failed its check: a move leaves it where it was.
    NotDone,
    /// It was copied or moved, but its marks stayed with the item it came from.
    MarksLeft,
}

/// Tells `job` of each item whose marks didn't come along, once an item. A move carries an item's marks as its copy
/// is made and again as its original goes, so `left` may name one twice.
fn tell_left(job: &Job, kind: JobKind, left: &[Uncarried]) {
    let mut told = std::collections::HashSet::new();
    let failures: Vec<Failure> = left
        .iter()
        .filter(|left| told.insert(left.source.as_str()))
        .map(|left| Failure::marks_left(kind, left))
        .collect();
    if !failures.is_empty() {
        job.set(|v| v.errors.extend(failures));
    }
}

impl Failure {
    /// An item that didn't go, at `path`, and why.
    fn not_done(path: String, error: String) -> Failure {
        Failure {
            path,
            kind: FailureKind::NotDone,
            error,
        }
    }

    /// What a job of `kind` says of an item whose marks didn't come along, named by the item as it was.
    fn marks_left(kind: JobKind, left: &Uncarried) -> Failure {
        let why = left.why.to_string();
        let error = match kind {
            JobKind::Copy => crate::said(
                english!("Copied, but its marks didn't come along: {why}"),
                &[("why", &why)],
            ),
            JobKind::Move => crate::said(
                english!("Moved, but its marks didn't come along: {why}"),
                &[("why", &why)],
            ),
        };
        Failure {
            path: left.source.clone(),
            kind: FailureKind::MarksLeft,
            error,
        }
    }
}

/// An item made where it was copied or moved to: Undo's way back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// Where the item came from.
    pub from: String,
    /// The item that was made.
    pub to: String,
}

/// What a job does with its sources.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JobKind {
    /// Copies the sources and leaves them.
    #[default]
    Copy,
    /// Copies the sources, then deletes the originals that were copied.
    Move,
}

/// Where a job is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JobState {
    /// Not started, and waiting for its turn.
    #[default]
    Waiting,
    /// Listing its sources and counting the work.
    Planning,
    /// Copying or moving files.
    Copying,
    /// Reading the copies back to compare them with the originals.
    Checking,
    /// Stopped by the user, and can be resumed.
    Paused,
    /// Waiting for the user to choose what to do about a name that is taken. See `conflict`.
    Asking,
    /// Finished. Items that failed, or went without their marks, are in `errors`.
    Done,
    /// Stopped by the user before it finished.
    Cancelled,
    /// Nothing was copied or moved (each item failed, or there was no room), or the worker panicked. `errors` says
    /// which.
    Failed,
}

impl JobState {
    /// Done, cancelled or failed.
    #[must_use]
    pub fn finished(self) -> bool {
        matches!(self, JobState::Done | JobState::Cancelled | JobState::Failed)
    }
}

/// A job, as the app shows it.
#[derive(Clone, Debug, Default)]
pub struct JobView {
    /// The job's number, unique while Glint runs.
    pub id: u64,
    /// Whether the job copies or moves.
    pub kind: JobKind,
    /// The paths of the items to copy or move, as text for the window: U+FFFD stands for an unpaired surrogate.
    /// Shared, as each event tells them again.
    pub sources: Arc<[String]>,
    /// The folder they go into, as text.
    pub dest: String,
    /// Whether the copies are read back and compared with the originals.
    pub verify: bool,
    /// Where the job is.
    pub state: JobState,
    /// The files to process. 0 until planning has counted them.
    pub files: u64,
    /// The files processed so far.
    pub files_done: u64,
    /// The bytes to process. 0 until planning has counted them.
    pub bytes: u64,
    /// The bytes processed so far.
    pub bytes_done: u64,
    /// Of `files_done`, those that weren't copied because their name was taken.
    pub skipped: u64,
    /// Of `files_done`, those that couldn't be copied. `errors` says why.
    pub failed: u64,
    /// Of `bytes_done`, the sizes of the files skipped and failed.
    pub uncopied_bytes: u64,
    /// While a big file is checked: the bytes read of it and of its copy so far, and how many there are.
    pub checking: (u64, u64),
    /// Files read back and found the same as their originals.
    pub verified: u64,
    /// The items a move has renamed into place, within a drive, and the files of those that went into a folder of their
    /// name. None of these files was copied, so they are in no other count.
    pub renamed: u64,
    /// The file being processed, as a path. None when the job isn't at a file.
    pub current: Option<String>,
    /// Bytes a second, lately.
    pub speed: f64,
    /// When it started and finished, in ms since 1970.
    pub started: Option<i64>,
    /// When it finished, in ms since 1970. None while it runs.
    pub finished: Option<i64>,
    /// Of `sources`, those that didn't go: there is no whole copy of them. Known once the job has ended.
    pub left_out: usize,
    /// Of `sources`, those that a move copied, and took nothing of away from where it was. Known once the job has ended.
    pub stayed: usize,
    /// The items that failed, and those that went without their marks. Once the job has ended, the ones that failed come
    /// first, and both stand by name.
    pub errors: Vec<Failure>,
    /// The name that's taken, while it asks what to do.
    pub conflict: Option<String>,
    /// What Undo takes back: the items made. Of a move that took anything away it is only what left where it was.
    pub made: Vec<Made>,
    /// What a move took away from where it was, with where it is now. A folder that something stayed in isn't among them,
    /// but the files and folders that left it are. An event has those that the events before it hadn't.
    pub went: Vec<Made>,
}

impl JobView {
    /// How many files it has copied.
    #[must_use]
    pub fn copied(&self) -> u64 {
        self.files_done.saturating_sub(self.skipped + self.failed)
    }

    /// What the job has done once it has ended, and with how many of its items. A move that took none of its originals
    /// away has copied them.
    #[must_use]
    pub fn outcome(&self) -> (JobKind, usize) {
        let made = self.sources.len().saturating_sub(self.left_out);
        if made > 0 && self.stayed == made {
            (JobKind::Copy, made)
        } else {
            (self.kind, made.saturating_sub(self.stayed))
        }
    }

    /// Takes note of a file of `size` bytes that isn't copied, with why it failed. Without that, its name was taken and
    /// it was skipped.
    fn leave_out(&mut self, size: u64, failure: Option<Failure>) {
        self.uncopied_bytes += size;
        if let Some(failure) = failure {
            self.failed += 1;
            self.errors.push(failure);
        } else {
            self.skipped += 1;
        }
    }

    /// The name of the item that `failure` is about. None when it is about the folder that they all go into, which has no
    /// room for them.
    #[must_use]
    pub fn failed_item<'a>(&self, failure: &'a Failure) -> Option<&'a str> {
        (failure.path != self.dest).then(|| base_name(&failure.path))
    }

    /// How many of its failures are of `kind`.
    #[must_use]
    pub fn failures(&self, kind: FailureKind) -> usize {
        self.errors.iter().filter(|failure| failure.kind == kind).count()
    }
}

/// What to do with a name that's taken.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Replace,
    Skip,
    Both,
}

/// What a running job is told, kept under the lock that `Job::wake` waits with, so that a change can't fall between
/// a wait's look and the wait.
#[derive(Clone, Copy, Default)]
struct Control {
    paused: bool,
    cancelled: bool,
    /// The answer about the name taken that the job asks about, once there is one.
    answer: Option<Answer>,
}

struct Job {
    view: Mutex<JobView>,
    /// The items and the folder as the file system holds them. The view's text has U+FFFD where a name has an
    /// unpaired surrogate, which also reads as a different name, so what the job works on is kept as paths.
    sources: Vec<PathBuf>,
    dest: PathBuf,
    /// Its `made` has been told: the first event that says it finished carries it, and only that one.
    made_told: AtomicBool,
    /// How many of its `went` have been told.
    went_told: AtomicUsize,
    control: Mutex<Control>,
    /// Whether `control` says paused or cancelled. Written only under its lock, and read without it, so that a job
    /// that's neither goes on without taking the lock.
    interrupted: AtomicBool,
    /// The answer for every name taken from now on, once one's said "for the rest too".
    always: Mutex<Option<Answer>>,
    /// Woken by every change to `control`.
    wake: Condvar,
    /// Held while it works, so that the PC doesn't go to sleep in the middle of a copy.
    awake: Mutex<Option<Awake>>,
    /// Since when, and from how many bytes on, the speed is counted.
    pace: Mutex<(Instant, u64)>,
}

impl Job {
    fn new(view: JobView, sources: Vec<PathBuf>, dest: PathBuf) -> Self {
        Job {
            view: Mutex::new(view),
            sources,
            dest,
            made_told: AtomicBool::new(false),
            went_told: AtomicUsize::new(0),
            control: Mutex::default(),
            interrupted: AtomicBool::new(false),
            always: Mutex::new(None),
            wake: Condvar::new(),
            awake: Mutex::new(None),
            pace: Mutex::new((Instant::now(), 0)),
        }
    }

    fn view(&self) -> MutexGuard<'_, JobView> {
        self.view.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, change: impl FnOnce(&mut JobView)) {
        change(&mut self.view());
        tell(false);
    }

    fn control(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes what the job is told, under the lock its waits look under, and wakes them to look again.
    fn steer(&self, change: impl FnOnce(&mut Control)) {
        let mut control = self.control();
        change(&mut control);
        self.interrupted
            .store(control.paused || control.cancelled, Ordering::SeqCst);
        drop(control);
        self.wake.notify_all();
    }

    /// Whether it's paused or cancelled by now.
    fn is_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst)
    }

    /// Waits while it's paused, and says that it is (false once it's cancelled).
    fn hold(&self) -> bool {
        // Neither paused nor cancelled, nearly always: no lock to take. A pause or a cancel that lands after this look
        // is seen at the next one. Only a look under the lock leads to a wait, so no wake-up is missed.
        if !self.is_interrupted() {
            return true;
        }
        let was = {
            // Under the lock that a resume needs, so that what the resume says of the state comes after this.
            let control = self.control();
            (control.paused && !control.cancelled)
                .then(|| std::mem::replace(&mut self.view().state, JobState::Paused))
                .filter(|was| *was != JobState::Paused)
        };
        if was.is_some() {
            tell(true);
        }
        let goes_on = !self
            .wait_while(|control| control.paused && !control.cancelled)
            .cancelled;
        // A resume says of every job that it copies: this one may have been counting or checking.
        if let Some(was) = was.filter(|_| goes_on) {
            self.view().state = was;
            tell(true);
        }
        goes_on
    }

    /// Waits for the answer about the name taken that it asks about (None once it's cancelled).
    fn answer(&self) -> Option<Answer> {
        let control = self.wait_while(|control| control.answer.is_none() && !control.cancelled);
        if control.cancelled { None } else { control.answer }
    }

    /// Waits for the user while `waits` says so. The PC may go to sleep until then.
    fn wait_while(&self, mut waits: impl FnMut(&Control) -> bool) -> Control {
        self.keep_awake(false);
        let control = *self
            .wake
            .wait_while(self.control(), |control| waits(control))
            .unwrap_or_else(PoisonError::into_inner);
        self.keep_awake(true);
        let done = self.view().bytes_done;
        self.pace_from(done);
        control
    }

    fn pace(&self) -> MutexGuard<'_, (Instant, u64)> {
        self.pace.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts the speed from `bytes` on, and from now: what was skipped, and the time the job waited, are no copying.
    fn pace_from(&self, bytes: u64) {
        *self.pace() = (Instant::now(), bytes);
    }

    /// Takes `time`, in which nothing was copied, out of what the speed is counted over.
    fn pace_without(&self, time: Duration) {
        let mut pace = self.pace();
        pace.0 = (pace.0 + time).min(Instant::now());
    }

    /// Says how fast it goes, once a second, now that `bytes` are done.
    fn keep_pace(&self, bytes: u64) {
        let mut pace = self.pace();
        let seconds = pace.0.elapsed().as_secs_f64();
        if seconds < 1.0 {
            return;
        }
        let speed = nearest_f64(bytes.saturating_sub(pace.1)) / seconds;
        *pace = (Instant::now(), bytes);
        drop(pace);
        // The second before counts too, so that the time left doesn't jump about.
        self.set(|v| {
            v.speed = if v.speed > 0.0 {
                f64::midpoint(v.speed, speed)
            } else {
                speed
            }
        });
    }

    /// Keeps the PC awake for this job, or lets it sleep again. Where Windows refuses, the copy goes on after the
    /// sleep.
    fn keep_awake(&self, on: bool) {
        let mut awake = self.awake.lock().unwrap_or_else(PoisonError::into_inner);
        if on != awake.is_some() {
            *awake = if on {
                Awake::new("Glint is copying files").ok()
            } else {
                None
            };
        }
    }

    fn stop(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst) && self.control().cancelled
    }
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Arc<Job>>,
    waiting: VecDeque<u64>,
    next: u64,
    app: Option<AppHandle>,
    worker: bool,
}

/// One queue for the whole app, so that copies started from any tab take their turns one at a time.
static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Default::default);
/// When the jobs were last told, held from the check to the emit so that the app hears reports in the order
/// they were taken. Apart from `QUEUE` so that a throttled call never waits for the queue's lock.
static TOLD: Mutex<Option<Instant>> = Mutex::new(None);

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The least time between two reports while bytes flow.
const REPORT_EVERY: Duration = Duration::from_millis(150);

/// Tells the app how the jobs are ([`REPORT_EVERY`] at most; at once when `now`). One report at a
/// time, from its snapshot to its emit, so that they are heard in the order they were taken.
fn tell(now: bool) {
    let mut told_at = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if !now && told_at.is_some_and(|t| t.elapsed() < REPORT_EVERY) {
        return;
    }
    *told_at = Some(Instant::now());
    let (app, views) = {
        let q = queue();
        (q.app.clone(), q.jobs.iter().map(|j| told(j)).collect::<Vec<_>>())
    };
    #[cfg(test)]
    hold_report();
    if let Some(app) = app {
        app.emit(Event::CopyQueue(views));
    }
}

/// Tells the app how the jobs are a moment later, whatever they do until then. Asked for thousands of times by then, it is
/// one report: each has all that the queue holds.
fn tell_soon() {
    static COMING: AtomicBool = AtomicBool::new(false);
    if !COMING.swap(true, Ordering::SeqCst) {
        async_runtime::spawn(async {
            tokio::time::sleep(REPORT_EVERY).await;
            COMING.store(false, Ordering::SeqCst);
            tell(true);
        });
    }
}

/// A report a test holds between its snapshot and its emit, to show the order two of them are said in.
#[cfg(test)]
struct HeldReport {
    /// The thread whose report is held; any other passes.
    thread: std::thread::ThreadId,
    /// Said once the report is held.
    reached: std::sync::mpsc::Sender<()>,
    /// Waited on until the test lets the report go.
    release: std::sync::mpsc::Receiver<()>,
}

/// The report a test asked to hold ([`HeldReport`]).
#[cfg(test)]
static HELD_REPORT: Mutex<Option<HeldReport>> = Mutex::new(None);

/// Waits where a test asked this thread's report to be held, between the snapshot and the emit.
#[cfg(test)]
fn hold_report() {
    let mut slot = HELD_REPORT.lock().unwrap_or_else(PoisonError::into_inner);
    if !slot
        .as_ref()
        .is_some_and(|held| held.thread == std::thread::current().id())
    {
        return;
    }
    let held = slot.take().expect("it was just seen");
    drop(slot);
    held.reached.send(()).expect("the test waits for the report");
    held.release.recv().expect("the test lets the report go");
}

/// A job as an event tells it. What it made (an entry for every item copied or moved so far) is what the app offers Undo
/// for once the job has finished: it goes in the first event that says so and in no other, where it made every event of
/// a big copy longer than the one before. What went is told once as well, but at once: whoever has it open follows it.
fn told(job: &Job) -> JobView {
    let view = job.view();
    let made = if view.state.finished() && !job.made_told.swap(true, Ordering::SeqCst) {
        view.made.clone()
    } else {
        Vec::new()
    };
    let told = job.went_told.swap(view.went.len(), Ordering::SeqCst);
    let went = view.went.get(told..).unwrap_or_default().to_vec();
    JobView {
        id: view.id,
        kind: view.kind,
        sources: view.sources.clone(),
        dest: view.dest.clone(),
        verify: view.verify,
        state: view.state,
        files: view.files,
        files_done: view.files_done,
        bytes: view.bytes,
        bytes_done: view.bytes_done,
        skipped: view.skipped,
        failed: view.failed,
        uncopied_bytes: view.uncopied_bytes,
        checking: view.checking,
        verified: view.verified,
        renamed: view.renamed,
        current: view.current.clone(),
        speed: view.speed,
        started: view.started,
        finished: view.finished,
        left_out: view.left_out,
        stayed: view.stayed,
        errors: view.errors.clone(),
        conflict: view.conflict.clone(),
        made,
        went,
    }
}

/// The job `id` of the queue.
///
/// # Errors
///
/// When there is no job with that id.
fn job(id: u64) -> Result<Arc<Job>, Error> {
    queue()
        .jobs
        .iter()
        .find(|j| j.view().id == id)
        .cloned()
        .ok_or(Error::NoJob)
}

/// Pauses the job `id`.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_pause(id: u64) -> Result<(), Error> {
    let job = job(id)?;
    job.steer(|control| control.paused = true);
    job.set(|v| {
        if v.state == JobState::Copying || v.state == JobState::Waiting {
            v.state = JobState::Paused;
        }
    });
    tell(true);
    Ok(())
}

/// Resumes the paused job `id`.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_resume(id: u64) -> Result<(), Error> {
    let job = job(id)?;
    job.steer(|control| control.paused = false);
    job.set(|v| {
        if v.state == JobState::Paused {
            v.state = if v.started.is_some() {
                JobState::Copying
            } else {
                JobState::Waiting
            };
        }
    });
    tell(true);
    Ok(())
}

/// Cancels the job `id`, leaving the files it copied or moved as they are.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_cancel(id: u64) -> Result<(), Error> {
    let job = job(id)?;
    job.steer(|control| control.cancelled = true);
    let waiting = {
        let mut q = queue();
        let before = q.waiting.len();
        q.waiting.retain(|&w| w != id);
        before != q.waiting.len()
    };
    if waiting {
        job.set(|v| {
            v.state = JobState::Cancelled;
            v.finished = Some(now_ms());
        });
    }
    tell(true);
    Ok(())
}

/// Answers a job asking about a name that's taken: "replace", "skip" or "both", for the rest too if `all`.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_answer(id: u64, answer: &str, all: bool) -> Result<(), Error> {
    let job = job(id)?;
    let answer = match answer {
        "replace" => Answer::Replace,
        "skip" => Answer::Skip,
        _ => Answer::Both,
    };
    if all {
        *job.always.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
    }
    job.steer(|control| control.answer = Some(answer));
    Ok(())
}

/// The jobs in the queue, in the order they were added.
#[must_use]
pub fn queue_jobs() -> Vec<JobView> {
    queue().jobs.iter().map(|j| j.view().clone()).collect()
}

/// Takes the finished jobs off the list.
pub fn queue_clear() {
    queue().jobs.retain(|j| !j.view().state.finished());
    tell(true);
}

/// The worker: one job at a time, in the order they came, while there are any.
fn work() {
    loop {
        let next = {
            let mut q = queue();
            let Some(id) = q.waiting.pop_front() else {
                q.worker = false;
                return;
            };
            q.jobs.iter().find(|j| j.view().id == id).cloned()
        };
        if let Some(job) = next {
            run_one(&job, run);
            tell(true);
        }
    }
}

/// Runs a job, with the PC kept awake. One that panics is finished as failed: the panic must not take the worker down,
/// or `worker` would stay set and every job after it would wait for good.
fn run_one(job: &Job, run: impl FnOnce(&Job)) {
    job.keep_awake(true);
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job))).is_err() {
        finish(job, JobState::Failed);
    }
    job.keep_awake(false);
}

/// A file to copy: where from, where to, its size, and the item it belongs to (by index).
struct Step {
    from: PathBuf,
    to: PathBuf,
    size: u64,
    item: usize,
}

fn finish(job: &Job, state: JobState) {
    job.set(|v| {
        v.state = state;
        v.current = None;
        v.conflict = None;
        v.finished = Some(now_ms());
        // They came as each worker met them.
        v.errors
            .sort_by_cached_key(|e| (e.kind != FailureKind::NotDone, natural_key(&e.path.to_lowercase())));
    });
    tell(true);
}

#[cfg(test)]
mod tests;
