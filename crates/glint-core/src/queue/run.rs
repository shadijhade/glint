//! Running one job. Small files are copied several at a time and big ones one at a time, each copy is checked when
//! asked, and a move then takes its originals away.

use super::copy::{copy_file, copy_plain};
use super::names::{ask, clear_read_only, free_name};
use super::plan::{enough_room, item_root, move_within_drive, plan};
use super::verify::same;
use super::{Answer, Failure, FileError, Job, JobKind, JobState, Made, Step, finish};
use glint_model::format::now_ms;
use glint_model::num::nearest_f64;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

pub(super) fn run(job: &Job) {
    type Todo = Vec<(usize, PathBuf)>;
    let (kind, sources, dest, verify) = {
        let v = job.view();
        (v.kind, v.sources.clone(), PathBuf::from(&v.dest), v.verify)
    };
    if !job.hold() {
        return finish(job, JobState::Cancelled);
    }
    job.set(|v| {
        v.state = JobState::Planning;
        v.started = Some(now_ms());
    });
    // A move within a drive: each item renamed into place, at once.
    let sources = if kind == JobKind::Move {
        move_within_drive(job, sources, &dest)
    } else {
        sources
    };
    let mut failures = Vec::new();
    let (steps, folders) = plan(&sources, &dest, &mut failures);
    let total: u64 = steps.iter().map(|s| s.size).sum();
    job.set(|v| {
        v.files = steps.len() as u64;
        v.bytes = total;
        v.errors.append(&mut failures);
        v.state = JobState::Copying;
    });
    if !enough_room(job, &sources, &dest, total) {
        return finish(job, JobState::Failed);
    }
    // What each item made there: a folder that wasn't there is Undo's to take back whole; a file, or
    // what went into a folder that was there already, is taken back file by file (never what was there).
    let fresh: Vec<bool> = sources.iter().map(|s| !item_root(&dest, s).exists()).collect();
    // Skip per-file `to.exists()` checks for items going into a newly created destination root when all roots are distinct.
    let distinct_roots = {
        let mut seen = std::collections::HashSet::with_capacity(sources.len());
        sources
            .iter()
            .all(|s| seen.insert(item_root(&dest, s).to_string_lossy().to_lowercase()))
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
    for (_, folder) in &work.folders {
        if let Err(e) = std::fs::create_dir_all(folder) {
            job.set(|v| {
                v.errors.push(Failure {
                    path: folder.to_string_lossy().into_owned(),
                    error: crate::fsx::describe(&e),
                });
            });
        }
    }
    let Some(todo) = work.ask_names() else {
        return finish(job, JobState::Cancelled);
    };
    // Small files go several at a time (where Windows' own copy goes one by one, a folder of thousands of
    // small files is mostly waiting on each file's opening and closing); big ones one at a time after, at
    // the drive's full speed, with progress inside each.
    let (small, large): (Todo, Todo) = todo.into_iter().partition(|(i, _)| work.steps[*i].size < SMALL_FILE);
    if !work.copy_small(&small) || !work.copy_large(&large) {
        return finish(job, JobState::Cancelled);
    }
    work.list_made_and_remove_originals();
    // Before the job says it is done, so what shows the copies next shows their marks.
    work.copies.carry();
    let state = if job.view().errors.is_empty() || job.view().files_done > 0 {
        JobState::Done
    } else {
        JobState::Failed
    };
    finish(job, state);
}

/// A job being copied: what it copies and what has been made so far.
struct Work<'a> {
    job: &'a Job,
    kind: JobKind,
    verify: bool,
    dest: PathBuf,
    sources: Vec<String>,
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
    /// Asks about the names that are taken: the files left to copy, each with where it goes. None when the job
    /// was cancelled.
    fn ask_names(&self) -> Option<Vec<(usize, PathBuf)>> {
        let (job, steps, done) = (self.job, &self.steps, &self.done);
        // Names that are taken are asked about first, in order (Replace, Skip, Keep both; for the rest too),
        // so the copying after can go several files at a time.
        let mut todo: Vec<(usize, PathBuf)> = Vec::with_capacity(steps.len());
        for (index, step) in steps.iter().enumerate() {
            if !job.hold() {
                return None;
            }
            let mut to = step.to.clone();
            if !(self.distinct_roots && self.fresh[step.item]) && to.exists() {
                match ask(job, &to) {
                    None => return None,
                    Some(Answer::Skip) => {
                        done.fetch_add(step.size, Ordering::Relaxed);
                        job.set(|v| {
                            v.files_done += 1;
                            v.bytes_done = done.load(Ordering::Relaxed);
                        });
                        continue;
                    }
                    Some(Answer::Both) => to = free_name(&to),
                    Some(Answer::Replace) => clear_read_only(&to),
                }
            }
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
            for _ in 0..workers {
                handles.push(scope.spawn(|| self.copy_small_files(small, &next, &stopped, &progress)));
            }
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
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
            if stopped.load(Ordering::SeqCst) || !job.hold() {
                stopped.store(true, Ordering::SeqCst);
                break;
            }
            let step = &steps[*index];
            match copy_plain(&step.from, to) {
                Ok(()) => {
                    copies.add(&step.from, to);
                    let good = !verify
                        || match same(&step.from, to, job) {
                            Ok(true) => {
                                progress.checked.fetch_add(1, Ordering::Relaxed);
                                true
                            }
                            Ok(false) => {
                                job.set(|v| {
                                    v.errors.push(Failure {
                                        path: to.to_string_lossy().into_owned(),
                                        error:
                                            "It differs from its original after copying: the copy is kept, to look at"
                                                .into(),
                                    });
                                });
                                false
                            }
                            Err(FileError::Cancelled) => {
                                stopped.store(true, Ordering::SeqCst);
                                break;
                            }
                            Err(e) => {
                                job.set(|v| {
                                    v.errors.push(Failure {
                                        path: to.to_string_lossy().into_owned(),
                                        error: format!("Couldn't check it: {e}"),
                                    });
                                });
                                false
                            }
                        };
                    mine.push((at, good));
                }
                Err(e) => job.set(|v| {
                    v.errors.push(Failure {
                        path: step.from.to_string_lossy().into_owned(),
                        error: crate::fsx::file_error(&e),
                    });
                }),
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
        let mut window = (Instant::now(), done.load(Ordering::Relaxed));
        for (index, to) in large {
            let step = &steps[*index];
            let to = to.clone();
            if !job.hold() {
                return false;
            }
            job.set(|v| v.current = Some(step.from.to_string_lossy().into_owned()));
            let base = done.load(Ordering::Relaxed);
            let result = copy_file(&step.from, &to, job, done, base);
            match result {
                Ok(()) => {
                    copies.add(&step.from, &to);
                    self.created[step.item].push((step.from.clone(), to.clone()));
                    let good = if verify {
                        job.set(|v| v.state = JobState::Checking);
                        let checked = same(&step.from, &to, job);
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
                                job.set(|v| {
                                    v.errors.push(Failure {
                                        path: to.to_string_lossy().into_owned(),
                                        error:
                                            "It differs from its original after copying: the copy is kept, to look at"
                                                .into(),
                                    });
                                });
                                false
                            }
                            Err(FileError::Cancelled) => return false,
                            Err(e) => {
                                job.set(|v| {
                                    v.errors.push(Failure {
                                        path: to.to_string_lossy().into_owned(),
                                        error: format!("Couldn't check it: {e}"),
                                    });
                                });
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
                Err(FileError::Cancelled) => return false,
                Err(e) => {
                    done.store(base + step.size, Ordering::Relaxed);
                    job.set(|v| {
                        v.errors.push(Failure {
                            path: step.from.to_string_lossy().into_owned(),
                            error: e.to_string(),
                        });
                    });
                }
            }
            // Speed over the last few seconds.
            let now = done.load(Ordering::Relaxed);
            let elapsed = window.0.elapsed().as_secs_f64();
            if elapsed >= 1.0 {
                let speed = nearest_f64(now - window.1) / elapsed;
                window = (Instant::now(), now);
                job.set(|v| v.speed = speed);
            }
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
        // a move takes the originals away.
        let made_folders: Vec<(String, String)> = self
            .folders
            .iter()
            .map(|(from, to)| (from.to_string_lossy().into_owned(), to.to_string_lossy().into_owned()))
            .collect();
        crate::marks::carry::carry(&made_folders, false);
        // Undo's list: a new folder whole, else each file made (with where it came from).
        for (i, source) in self.sources.iter().enumerate() {
            let root = item_root(dest, source);
            let made: Vec<Made> = if self.fresh[i] && Path::new(source).is_dir() && root.exists() {
                vec![Made {
                    from: source.clone(),
                    to: root.to_string_lossy().into_owned(),
                }]
            } else {
                self.created[i]
                    .iter()
                    .map(|(from, to)| Made {
                        from: from.to_string_lossy().into_owned(),
                        to: to.to_string_lossy().into_owned(),
                    })
                    .collect()
            };
            job.set(|v| v.made.extend(made));
            // A move: the originals that were copied (and checked) go, file by file, then the folders left
            // empty; what was skipped or failed stays where it was.
            if self.kind == JobKind::Move {
                // The copies have their marks before an original goes; then the line an original had beside it or on
                // this PC goes with it. Never sooner: a move that is stopped, or a copy that fails its check, leaves
                // the original as it was, marks and all.
                copies.carry();
                let mut gone = Vec::new();
                for (from, to) in &self.copied_from[i] {
                    match std::fs::remove_file(from) {
                        Ok(()) => gone.push((from.to_string_lossy().into_owned(), to.to_string_lossy().into_owned())),
                        Err(e) => job.set(|v| {
                            v.errors.push(Failure {
                                path: from.to_string_lossy().into_owned(),
                                error: format!("Copied, but the original couldn't go: {e}"),
                            });
                        }),
                    }
                }
                crate::marks::carry::carry_files(&gone, true);
                if Path::new(source).is_dir() {
                    remove_empty(Path::new(source));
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
        let speed = nearest_f64(bytes) / self.started.elapsed().as_secs_f64().max(0.001);
        self.job.set(|v| {
            v.files_done += new_files;
            v.verified += new_checked;
            v.bytes_done = bytes;
            v.speed = speed;
            if let Some(current) = current {
                v.current = Some(current.to_string_lossy().into_owned());
            }
        });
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
/// would write a folder's `.glint-marks` again for every file in it.
#[derive(Default)]
struct Copies(Mutex<Vec<(String, String)>>);

impl Copies {
    const AT_ONCE: usize = 512;

    fn add(&self, from: &Path, to: &Path) {
        let full = {
            let mut pairs = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            pairs.push((from.to_string_lossy().into_owned(), to.to_string_lossy().into_owned()));
            (pairs.len() >= Self::AT_ONCE).then(|| std::mem::take(&mut *pairs))
        };
        if let Some(pairs) = full {
            crate::marks::carry::carry_files(&pairs, false);
        }
    }

    fn carry(&self) {
        let pairs = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        crate::marks::carry::carry_files(&pairs, false);
    }
}

impl Drop for Copies {
    fn drop(&mut self) {
        self.carry();
    }
}

/// Removes a folder's empty folders, from the bottom up, and the folder itself if it ends up empty.
fn remove_empty(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove_empty(&entry.path());
            }
        }
    }
    crate::fsx::tidy(std::fs::remove_dir(dir));
}

/// Files under this size are copied several at a time.
pub(super) const SMALL_FILE: u64 = 1 << 20;
/// How often (ms) the small files' workers bring the job's view and the app up to date.
const TELL_EVERY_MS: u64 = 75;
/// The most small files copied at once.
const SMALL_WORKERS: usize = 8;
/// Tests: how many workers the small files get (0: as usual). A static, as a test can't hand it to the run.
#[cfg(test)]
pub(super) static FORCE_WORKERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many threads copy `count` small files: one for a few files, else up to `SMALL_WORKERS`.
fn small_workers(count: usize) -> usize {
    let workers = if count >= 16 {
        std::thread::available_parallelism()
            .map_or(4, NonZero::get)
            .clamp(2, SMALL_WORKERS)
    } else {
        1
    };
    #[cfg(test)]
    let workers = match FORCE_WORKERS.load(Ordering::Relaxed) {
        0 => workers,
        n => n,
    };
    workers
}
