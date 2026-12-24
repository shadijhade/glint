//! Running one job. Small files are copied several at a time and big ones one at a time, each copy is checked when
//! asked, and a move then takes its originals away.

use super::copy::{copy_failure, copy_file, copy_plain, make_folder, workers};
use super::names::{ask, clear_for_replacing, clear_read_only, free_name, key};
use super::plan::{enough_room, item_root, move_within_drive, plan};
use super::verify::same;
use super::{
    Answer, Failure, FailureKind, FileError, Job, JobKind, JobState, Made, Step, finish, tell_left, tell_soon,
};
use crate::marks::Transfer;
use crate::marks::carry::Uncarried;
use crate::said;
use glint_model::english;
use glint_model::format::now_ms;
use glint_model::paths::{base_name, into_text};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

pub(super) fn run(job: &Job) {
    type Todo = Vec<(usize, PathBuf)>;
    let (kind, verify) = {
        let v = job.view();
        (v.kind, v.verify)
    };
    let (sources, dest) = (job.sources.clone(), job.dest.clone());
    if !job.hold() {
        return finish(job, JobState::Cancelled);
    }
    job.set(|v| {
        v.state = JobState::Planning;
        v.started = Some(now_ms());
    });
    // A move within a drive: each item renamed into place, at once. The items whose marks didn't come along are told
    // once the job has ended, so they don't make a job that moved everything a failed one.
    let (sources, renamed_left) = if kind == JobKind::Move {
        move_within_drive(job, sources, &dest)
    } else {
        (sources, Vec::new())
    };
    let mut failures = Vec::new();
    let (steps, folders) = plan(job, &sources, &dest, &mut failures);
    if job.stop() {
        tell_left(job, kind, &renamed_left);
        return finish(job, JobState::Cancelled);
    }
    let total: u64 = steps.iter().map(|s| s.size).sum();
    job.set(|v| {
        v.files = steps.len() as u64;
        v.bytes = total;
        v.errors.append(&mut failures);
        v.state = JobState::Copying;
    });
    if !enough_room(job, &sources, &dest, total) {
        tell_left(job, kind, &renamed_left);
        return finish(job, ended(job));
    }
    // What each item made there: a folder that wasn't there is Undo's to take back whole; a file, or
    // what went into a folder that was there already, is taken back file by file (never what was there).
    let fresh: Vec<bool> = sources.iter().map(|s| !item_root(&dest, s).exists()).collect();
    // Skip per-file `to.exists()` checks for items going into a newly created destination root when all roots are
    // distinct. They are compared as text without case, as Windows compares names; two names that differ only in
    // an unpaired surrogate read alike, which only costs the checks.
    let distinct_roots = {
        let mut seen = HashSet::with_capacity(sources.len());
        sources
            .iter()
            .all(|s| seen.insert(into_text(item_root(&dest, s)).to_lowercase()))
    };
    let created: Vec<Vec<(PathBuf, PathBuf)>> = vec![Vec::new(); sources.len()];
    // The originals copied (and checked) whole, with their copies: a move's to delete.
    let copied_from: Vec<Vec<(PathBuf, PathBuf)>> = vec![Vec::new(); sources.len()];
    let mut work = Work {
        job,
        kind,
        verify,
        dest,
        sources,
        steps,
        folders,
        fresh,
        distinct_roots,
        created,
        copied_from,
        copies: Copies::default(),
        done: Arc::new(AtomicU64::new(0)),
    };
    work.copies.keep_left(renamed_left);
    for (from, folder) in &work.folders {
        if let Err(e) = make_folder(from, folder) {
            job.set(|v| {
                v.errors
                    .push(Failure::not_done(into_text(folder), crate::fsx::describe(&e)));
            });
        }
    }
    let Some(todo) = work.ask_names() else {
        return work.end(JobState::Cancelled);
    };
    // Small files go several at a time (where Windows' own copy goes one by one, a folder of thousands of
    // small files is mostly waiting on each file's opening and closing); big ones one at a time after, at
    // the drive's full speed, with progress inside each.
    let (small, large): (Todo, Todo) = todo.into_iter().partition(|(i, _)| work.steps[*i].size < SMALL_FILE);
    if !work.copy_small(&small) || !work.copy_large(&large) {
        return work.end(JobState::Cancelled);
    }
    work.list_made_and_remove_originals();
    work.end(ended(job));
}

/// How a job that nobody stopped has ended: done when anything was copied or moved or nothing failed, else failed.
fn ended(job: &Job) -> JobState {
    let view = job.view();
    if view.copied() > 0 || view.renamed > 0 || view.failures(FailureKind::NotDone) == 0 {
        JobState::Done
    } else {
        JobState::Failed
    }
}

/// A job being copied: what it copies and what has been made so far.
struct Work<'a> {
    job: &'a Job,
    kind: JobKind,
    verify: bool,
    dest: PathBuf,
    sources: Vec<PathBuf>,
    steps: Vec<Step>,
    folders: Vec<(PathBuf, PathBuf)>,
    fresh: Vec<bool>,
    distinct_roots: bool,
    created: Vec<Vec<(PathBuf, PathBuf)>>,
    copied_from: Vec<Vec<(PathBuf, PathBuf)>>,
    copies: Copies,
    done: Arc<AtomicU64>,
}

impl Work<'_> {
    /// Ends the job as `state`. Before the job says it ended, the copies get their marks, so what shows them next
    /// shows their marks, and each item whose marks didn't come along is among its failures, once.
    fn end(&self, state: JobState) {
        self.copies.carry();
        tell_left(self.job, self.kind, &self.copies.take_left());
        finish(self.job, state);
    }

    /// Asks about the names that are taken: the files left to copy, each with where it goes. None when the job
    /// was cancelled.
    fn ask_names(&self) -> Option<Vec<(usize, PathBuf)>> {
        let (job, steps, done) = (self.job, &self.steps, &self.done);
        // A file that isn't copied is done with.
        let leave_out = |size: u64, failure: Option<Failure>| {
            let now = done.fetch_add(size, Ordering::Relaxed) + size;
            job.set(|v| {
                v.files_done += 1;
                v.bytes_done = now;
                v.leave_out(size, failure);
            });
        };
        // Names that are taken are asked about first, in order (Replace, Skip, Keep both; for the rest too),
        // so the copying after can go several files at a time.
        let mut todo: Vec<(usize, PathBuf)> = Vec::with_capacity(steps.len());
        // The names this job has handed out so far: nothing is copied yet, so the disk doesn't hold them.
        let mut planned: HashSet<String> = HashSet::with_capacity(steps.len());
        for (index, step) in steps.iter().enumerate() {
            if !job.hold() {
                return None;
            }
            let mut to = step.to.clone();
            let taken = planned.contains(&key(&to));
            if !(self.distinct_roots && self.fresh[step.item]) && (to.exists() || taken) {
                match ask(job, &to) {
                    None => return None,
                    Some(Answer::Skip) => {
                        leave_out(step.size, None);
                        continue;
                    }
                    Some(Answer::Both) => {
                        if let Some(free) = free_name(&to, &planned) {
                            to = free;
                        } else {
                            let why = said(english!("Every numbered name is taken too, so it wasn't copied"), &[]);
                            leave_out(step.size, Some(Failure::not_done(into_text(&to), why)));
                            continue;
                        }
                    }
                    Some(Answer::Replace) => clear_for_replacing(&to),
                }
            }
            planned.insert(key(&to));
            todo.push((index, to));
        }
        Some(todo)
    }

    /// Copies the small files, several at a time. False when the job was stopped.
    fn copy_small(&mut self, small: &[(usize, PathBuf)]) -> bool {
        let progress = SmallProgress::new(self.job, &self.done);
        let stopped = AtomicBool::new(false);
        let next = AtomicUsize::new(0);
        let workers = small_workers(small.len());
        // Per worker: which small files it copied (their place in `small`), and whether each is good to take the
        // original of (copied, and checked when asked).
        let made: Vec<Vec<(usize, bool)>> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for index in 0..workers {
                let worker = || self.copy_small_files(small, &next, &stopped, &progress);
                match std::thread::Builder::new()
                    .name(format!("queue-copy-{index}"))
                    .spawn_scoped(scope, worker)
                {
                    Ok(handle) => handles.push(handle),
                    Err(_) => self.thread_failed(),
                }
            }
            handles
                .into_iter()
                .filter_map(|h| {
                    if let Ok(made) = h.join() {
                        Some(made)
                    } else {
                        self.thread_failed();
                        None
                    }
                })
                .collect()
        });
        progress.tell(None);
        if stopped.load(Ordering::SeqCst) {
            return false;
        }
        let mut ordered: Vec<(usize, bool)> = made.into_iter().flatten().collect();
        ordered.sort_unstable_by_key(|(at, _)| *at);
        for (at, good) in ordered {
            let (index, to) = &small[at];
            let step = &self.steps[*index];
            self.created[step.item].push((step.from.clone(), to.clone()));
            if good {
                self.copied_from[step.item].push((step.from.clone(), to.clone()));
            }
        }
        true
    }

    /// Reports a small-copy worker that couldn't start or panicked. What it copied before is dropped, so a move
    /// takes none of its originals away: nothing is lost, and the job says it went wrong.
    fn thread_failed(&self) {
        self.job.set(|v| {
            v.errors.push(Failure::not_done(
                into_text(&self.dest),
                said(english!("A copying thread failed unexpectedly"), &[]),
            ));
        });
    }

    /// One of the small files' workers: copies the next file of `small` until none is left or the job stops. Returns
    /// the files it copied (their place in `small`), each with whether it is good to take the original of.
    fn copy_small_files(
        &self,
        small: &[(usize, PathBuf)],
        next: &AtomicUsize,
        stopped: &AtomicBool,
        progress: &SmallProgress<'_>,
    ) -> Vec<(usize, bool)> {
        let (job, verify) = (self.job, self.verify);
        let (steps, copies, done) = (&self.steps, &self.copies, &self.done);
        let mut mine: Vec<(usize, bool)> = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some((index, to)) = small.get(at) else { break };
            #[cfg(test)]
            {
                assert!(!is_named(to, "glint-test-panic-on-purpose.bin"), "on purpose");
                cancel_on_purpose(job, to);
            }
            if stopped.load(Ordering::SeqCst) || !job.hold() {
                stopped.store(true, Ordering::SeqCst);
                break;
            }
            let step = &steps[*index];
            match copy_plain(&step.from, to) {
                Ok(()) => {
                    copies.add(&step.from, to);
                    let good = !verify
                        || match same(&step.from, to, job, &|_| ()) {
                            Ok(true) => {
                                progress.checked.fetch_add(1, Ordering::Relaxed);
                                true
                            }
                            Ok(false) => {
                                job.set(|v| v.errors.push(differs(to)));
                                false
                            }
                            Err(FileError::Cancelled) => {
                                stopped.store(true, Ordering::SeqCst);
                                break;
                            }
                            Err(e) => {
                                job.set(|v| v.errors.push(unchecked(to, &e)));
                                false
                            }
                        };
                    mine.push((at, good));
                }
                Err(e) => {
                    let failure = copy_failure(&step.from, to, &e);
                    job.set(|v| v.leave_out(step.size, Some(failure)));
                }
            }
            done.fetch_add(step.size, Ordering::Relaxed);
            progress.file_done(&step.from);
        }
        mine
    }

    /// Copies the big files, one at a time. False when the job was stopped.
    fn copy_large(&mut self, large: &[(usize, PathBuf)]) -> bool {
        let (job, verify) = (self.job, self.verify);
        let (steps, copies, done) = (&self.steps, &self.copies, &self.done);
        // A file that was stopped isn't among those done, so its bytes aren't among theirs.
        let stopped_after = |bytes: u64| {
            done.store(bytes, Ordering::Relaxed);
            job.set(|v| v.bytes_done = bytes);
            false
        };
        for (index, to) in large {
            let step = &steps[*index];
            let to = to.clone();
            if !job.hold() {
                return false;
            }
            job.set(|v| v.current = Some(into_text(&step.from)));
            let base = done.load(Ordering::Relaxed);
            let result = copy_file(&step.from, &to, job, done, base);
            match result {
                Ok(()) => {
                    copies.add(&step.from, &to);
                    self.created[step.item].push((step.from.clone(), to.clone()));
                    let good = if verify {
                        job.set(|v| {
                            v.state = JobState::Checking;
                            v.checking = (0, step.size.saturating_mul(2));
                        });
                        let began = Instant::now();
                        let checked = same(&step.from, &to, job, &|read| {
                            job.set(|v| v.checking.0 += read as u64);
                        });
                        job.pace_without(began.elapsed());
                        job.set(|v| {
                            if v.state == JobState::Checking {
                                v.state = JobState::Copying;
                            }
                        });
                        match checked {
                            Ok(true) => {
                                job.set(|v| v.verified += 1);
                                true
                            }
                            Ok(false) => {
                                job.set(|v| v.errors.push(differs(&to)));
                                false
                            }
                            Err(FileError::Cancelled) => return stopped_after(base),
                            Err(e) => {
                                job.set(|v| v.errors.push(unchecked(&to, &e)));
                                false
                            }
                        }
                    } else {
                        true
                    };
                    if good {
                        self.copied_from[step.item].push((step.from.clone(), to.clone()));
                    }
                    done.store(base + step.size, Ordering::Relaxed);
                }
                Err(FileError::Cancelled) => return stopped_after(base),
                Err(e) => {
                    done.store(base + step.size, Ordering::Relaxed);
                    job.pace_from(base + step.size);
                    let failure = match e {
                        FileError::Copy(e) => copy_failure(&step.from, &to, &e),
                        other => Failure::not_done(into_text(&step.from), other.to_string()),
                    };
                    job.set(|v| v.leave_out(step.size, Some(failure)));
                }
            }
            let now = done.load(Ordering::Relaxed);
            job.keep_pace(now);
            job.set(|v| {
                v.files_done += 1;
                v.bytes_done = now;
            });
        }
        true
    }

    /// Carries the folders' marks, lists what was made for Undo, and for a move takes the originals away.
    fn list_made_and_remove_originals(&self) {
        let (job, copies, dest) = (self.job, &self.copies, &self.dest);
        // A folder's own marks: no copy takes a folder's streams, so they are read and written (marks::carry), before
        // a move takes the originals away. Marks take a path as text.
        let made_folders: Vec<(String, String)> = self
            .folders
            .iter()
            .map(|(from, to)| (into_text(from), into_text(to)))
            .collect();
        copies.keep_left(crate::marks::carry::carry(&made_folders, Transfer::Copy));
        // Undo's list: a new folder whole, else each file made (with where it came from).
        for (i, source) in self.sources.iter().enumerate() {
            let root = item_root(dest, source);
            let made: Vec<Made> = if self.fresh[i] && source.is_dir() && root.exists() {
                vec![Made {
                    from: into_text(source),
                    to: into_text(&root),
                }]
            } else {
                self.created[i]
                    .iter()
                    .map(|(from, to)| Made {
                        from: into_text(from),
                        to: into_text(to),
                    })
                    .collect()
            };
            job.set(|v| v.made.extend(made));
            // A move: the originals that were copied (and checked) go, file by file, then the folders left
            // empty; what was skipped or failed stays where it was.
            if self.kind == JobKind::Move {
                let is_folder = source.is_dir();
                let _unwatched = is_folder.then(|| crate::watch::let_go_below(&[into_text(source)]));
                // The copies have their marks before an original goes; then the line an original had beside it or on
                // this PC goes with it. Never sooner: a move that is stopped, or a copy that fails its check, leaves
                // the original as it was, marks and all.
                copies.carry();
                let mut gone = Vec::new();
                for (from, to) in &self.copied_from[i] {
                    match std::fs::remove_file(from) {
                        Ok(()) => gone.push((into_text(from), into_text(to))),
                        Err(e) => job.set(|v| {
                            v.errors.push(Failure::not_done(
                                into_text(from),
                                said(
                                    english!("Copied, but the original couldn't go: {error}"),
                                    &[("error", &crate::fsx::words(&e))],
                                ),
                            ));
                        }),
                    }
                }
                copies.keep_left(crate::marks::carry::carry_files(&gone, Transfer::Move));
                if is_folder {
                    remove_empty(source);
                    if !source.exists() {
                        // It stands for all that was in it, but for what has another name there.
                        gone.retain(|(from, to)| base_name(from) != base_name(to));
                        gone.push((into_text(source), into_text(&root)));
                    }
                }
                let went = gone.into_iter().map(|(from, to)| Made { from, to });
                job.set(|v| v.went.extend(went));
                // The next item can take long. A tab in this folder is not to find it gone meanwhile.
                if is_folder {
                    tell_soon();
                }
            }
        }
    }
}

/// What the small files' workers have done, counted with atomics. The job's view is brought up to date every
/// `TELL_EVERY_MS` milliseconds by whichever worker comes by then, not by every file.
struct SmallProgress<'a> {
    job: &'a Job,
    done: &'a AtomicU64,
    started: Instant,
    files: AtomicU64,
    checked: AtomicU64,
    /// The files done and checked that the job's view has been told of.
    reported: Mutex<(u64, u64)>,
    last_tell: AtomicU64,
}

impl<'a> SmallProgress<'a> {
    fn new(job: &'a Job, done: &'a AtomicU64) -> Self {
        job.pace_from(done.load(Ordering::Relaxed));
        SmallProgress {
            job,
            done,
            started: Instant::now(),
            files: AtomicU64::new(0),
            checked: AtomicU64::new(0),
            reported: Mutex::new((0, 0)),
            last_tell: AtomicU64::new(0),
        }
    }

    /// Brings the job's view up to date, with `current` as the file being copied when given.
    fn tell(&self, current: Option<&Path>) {
        let mut reported = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        let (files, checked) = (self.files.load(Ordering::Relaxed), self.checked.load(Ordering::Relaxed));
        let (new_files, new_checked) = (files - reported.0, checked - reported.1);
        *reported = (files, checked);
        let bytes = self.done.load(Ordering::Relaxed);
        self.job.set(|v| {
            v.files_done += new_files;
            v.verified += new_checked;
            v.bytes_done = bytes;
            if let Some(current) = current {
                v.current = Some(into_text(current));
            }
        });
        self.job.keep_pace(bytes);
    }

    /// Counts the file copied from `from` as done, and tells the job's view when it's time.
    fn file_done(&self, from: &Path) {
        self.files.fetch_add(1, Ordering::Relaxed);
        let at_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let last = self.last_tell.load(Ordering::Relaxed);
        if at_ms >= last + TELL_EVERY_MS
            && self
                .last_tell
                .compare_exchange(last, at_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.tell(Some(from));
        }
    }
}

/// The copies a job made, whose marks follow them where they are kept beside the files or on this PC and not in
/// them (`marks::carry`): some hundreds at a time, and when the job ends however it ends. One file at a time
/// would write a folder's `.glint-marks` again for every file in it. The pairs are text, which marks take.
#[derive(Default)]
struct Copies {
    pairs: Mutex<Vec<(String, String)>>,
    /// The items whose marks didn't come along, for the job to tell when it ends.
    left: Mutex<Vec<Uncarried>>,
}

impl Copies {
    const AT_ONCE: usize = 512;

    fn add(&self, from: &Path, to: &Path) {
        let full = {
            let mut pairs = self.pairs.lock().unwrap_or_else(PoisonError::into_inner);
            pairs.push((into_text(from), into_text(to)));
            (pairs.len() >= Self::AT_ONCE).then(|| std::mem::take(&mut *pairs))
        };
        if let Some(pairs) = full {
            self.keep_left(crate::marks::carry::carry_files(&pairs, Transfer::Copy));
        }
    }

    fn carry(&self) {
        let pairs = std::mem::take(&mut *self.pairs.lock().unwrap_or_else(PoisonError::into_inner));
        if !pairs.is_empty() {
            self.keep_left(crate::marks::carry::carry_files(&pairs, Transfer::Copy));
        }
    }

    /// Keeps the items whose marks didn't come along.
    fn keep_left(&self, left: Vec<Uncarried>) {
        if !left.is_empty() {
            self.left.lock().unwrap_or_else(PoisonError::into_inner).extend(left);
        }
    }

    /// The items whose marks didn't come along, taken.
    fn take_left(&self) -> Vec<Uncarried> {
        std::mem::take(&mut *self.left.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Drop for Copies {
    /// Every way a job ends carries first (`Work::end`), so pairs are left only when its thread unwinds. Their marks
    /// still follow, and no job is left to tell.
    fn drop(&mut self) {
        self.carry();
    }
}

/// The copy at `to` that reads back unlike its original.
fn differs(to: &Path) -> Failure {
    Failure::not_done(
        into_text(to),
        said(
            english!("It differs from its original after copying: the copy is kept, to look at"),
            &[],
        ),
    )
}

/// The copy at `to` that couldn't be read back, or whose original couldn't, and why.
fn unchecked(to: &Path, error: &FileError) -> Failure {
    Failure::not_done(
        into_text(to),
        said(english!("Couldn't check it: {error}"), &[("error", &error.to_string())]),
    )
}

/// Removes a folder's empty folders, from the bottom up, and the folder itself if it ends up empty. A link, a
/// junction too, is removed itself and never walked through: what it points at was not moved.
fn remove_empty(dir: &Path) {
    if is_link(dir) {
        crate::fsx::tidy(std::fs::remove_dir(dir));
        return;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove_empty(&entry.path());
            }
        }
    }
    if std::fs::remove_dir(dir).is_err() && std::fs::read_dir(dir).is_ok_and(|mut left| left.next().is_none()) {
        // Windows doesn't remove a read-only folder.
        clear_read_only(dir);
        crate::fsx::tidy(std::fs::remove_dir(dir));
    }
}

/// Whether `path` is a link itself, a junction included, rather than what it points at.
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Files under this size are copied several at a time.
pub(super) const SMALL_FILE: u64 = 1 << 20;
/// How often (ms) the small files' workers bring the job's view and the app up to date.
const TELL_EVERY_MS: u64 = 75;
/// Tests: how many workers the small files get (0: as usual). A static, as a test can't hand it to the run.
#[cfg(test)]
pub(super) static FORCE_WORKERS: AtomicUsize = AtomicUsize::new(0);

/// Tests: files that only one test makes, so no other test's job does what their names say.
#[cfg(test)]
fn is_named(to: &Path, name: &str) -> bool {
    to.file_name().is_some_and(|own| own == name)
}

/// Tests: cancels `job` as it gets to a file of this name.
#[cfg(test)]
pub(super) fn cancel_on_purpose(job: &Job, to: &Path) {
    if is_named(to, "glint-test-cancel-on-purpose.bin") {
        job.steer(|control| control.cancelled = true);
    }
}

/// How many threads copy `count` small files.
fn small_workers(count: usize) -> usize {
    let workers = workers(count);
    #[cfg(test)]
    let workers = match FORCE_WORKERS.load(Ordering::Relaxed) {
        0 => workers,
        n => n,
    };
    workers
}
