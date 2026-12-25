//! Running one job. Small files are copied several at a time and big ones one at a time, each copy is checked when
//! asked, and a move then takes its originals away.
//!
//! A name can end in a dot or a space, which Windows drops from a path that is given to it as it is: "report." would be
//! "report", another file. Each path that goes to the standard library goes through [`exact_path`].

use super::copy::{copy_failure, copy_file, copy_plain, make_folder, workers};
use super::names::{ask, clear_read_only, free_name, key};
use super::plan::{enough_room, is_link, is_taken, item_root, move_within_drive, plan, rename_into, within_drive};
use super::verify::same;
use super::{
    Answer, Failure, FailureKind, FileError, Job, JobKind, JobState, Made, Step, finish, tell_left, tell_soon,
};
use crate::fsx::{Fingerprint, fingerprint};
use crate::marks::Transfer;
use crate::marks::beside::Leaving;
use crate::marks::carry::{Uncarried, carry, carry_files, carry_merged, take_lines};
use crate::said;
use glint_model::english;
use glint_model::format::now_ms;
use glint_model::marks::BESIDE_NAME;
use glint_model::paths::{base_name, into_text};
use glint_win::security::inheritance::FolderRights;
use glint_win::text::exact_path;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

/// A file to copy.
struct ToCopy {
    /// Its place among the steps.
    step: usize,
    to: PathBuf,
    /// Whether it goes over the file that is there: only over one that was asked about.
    replace: bool,
    /// The bytes that it takes there. A file that is replaced gives its own back.
    room: u64,
}

/// A whole copy of a file, checked when asked: a move can take the original.
struct Whole {
    /// The original, and the copy.
    file: (PathBuf, PathBuf),
    /// What the original was like right before it was copied. Only a move asks.
    was: Option<Fingerprint>,
}

/// A small file that was copied.
struct SmallCopy {
    /// Its place among them.
    at: usize,
    /// Whether the copy is good to take the original of.
    good: bool,
    /// [`Whole::was`].
    was: Option<Fingerprint>,
}

pub(super) fn run(job: &Job) {
    let kind = job.view().kind;
    let sources = job.sources.clone();
    if !job.hold() {
        return finish(job, JobState::Cancelled);
    }
    job.set(|v| {
        v.state = JobState::Planning;
        v.started = Some(now_ms());
    });
    let _leaving = (kind == JobKind::Move).then(|| Leaving::of(&sources));
    // A move within a drive: each item renamed into place, at once. The items whose marks didn't come along are told
    // once the job has ended, so they don't make a job that moved everything a failed one.
    if kind == JobKind::Move {
        let (left, uncarried) = move_within_drive(job, sources, &job.dest);
        copy(job, left, uncarried);
    } else {
        copy(job, sources, Vec::new());
    }
}

/// Copies `sources`, and for a move takes the originals away. `renamed_left` are the items it has renamed already whose marks
/// didn't come along.
pub(super) fn copy(job: &Job, sources: Vec<PathBuf>, renamed_left: Vec<Uncarried>) {
    let (kind, dest) = (job.view().kind, &job.dest);
    let mut failures = Vec::new();
    let (steps, folders) = plan(job, &sources, dest, &mut failures);
    if job.stop() {
        tell_left(job, kind, &renamed_left);
        job.set(|v| v.left_out = sources.len());
        return finish(job, JobState::Cancelled);
    }
    let total: u64 = steps.iter().map(|s| s.size).sum();
    job.set(|v| {
        v.files = steps.len() as u64;
        v.bytes = total;
        v.errors.append(&mut failures);
        v.state = JobState::Copying;
    });
    let mut work = Work::new(job, sources, steps, folders);
    work.copies.keep_left(renamed_left);
    let Some(settled) = work.ask_names() else {
        return work.end(true);
    };
    // Only now is it known what is copied. Nothing is made or changed there before.
    let room = settled.room();
    if !enough_room(job, &work.sources, dest, room) {
        return work.end(false);
    }
    work.begun = true;
    work.make_folders();
    let left = work.rename_files(settled);
    // What Windows couldn't rename is copied after all.
    if left.room() > room && !job.stop() && !enough_room(job, &work.sources, dest, left.room()) {
        work.list_made_and_remove_originals();
        return work.end(false);
    }
    // Small files go several at a time (where Windows' own copy goes one by one, a folder of thousands of
    // small files is mostly waiting on each file's opening and closing); big ones one at a time after, at
    // the drive's full speed, with progress inside each.
    let (small, large): (Vec<ToCopy>, Vec<ToCopy>) = left
        .0
        .into_iter()
        .partition(|file| work.steps[file.step].size < SMALL_FILE);
    if !work.copy_small(&small) || !work.copy_large(&large) {
        // What was copied stays, and Undo can take it back. What a move copied is all still where it was, so it lists only
        // what it renamed: putting its copies back would find their names taken.
        if kind == JobKind::Copy {
            work.list_made();
        } else if work.renamed.iter().any(|files| !files.is_empty()) {
            work.copied_from.iter_mut().for_each(Vec::clear);
            work.list_made_and_remove_originals();
        }
        return work.end(true);
    }
    #[cfg(test)]
    if let Some(meanwhile) = ONCE_COPIED.take() {
        meanwhile();
    }
    work.list_made_and_remove_originals();
    work.end(false);
}

/// How a job that nobody stopped has ended: failed when something did and none of its items went.
fn ended(job: &Job) -> JobState {
    let view = job.view();
    if view.outcome().1 > 0 || view.failures(FailureKind::NotDone) == 0 {
        JobState::Done
    } else {
        JobState::Failed
    }
}

/// What a job copies once the names that are taken are settled.
pub(super) struct Settled(Vec<ToCopy>);

impl Settled {
    /// The bytes that the copies take there.
    pub(super) fn room(&self) -> u64 {
        self.0.iter().fold(0, |room, file| room.saturating_add(file.room))
    }
}

/// A job being copied: what it copies and what has been made so far.
pub(super) struct Work<'a> {
    job: &'a Job,
    kind: JobKind,
    verify: bool,
    dest: PathBuf,
    sources: Vec<PathBuf>,
    steps: Vec<Step>,
    folders: Vec<(PathBuf, PathBuf)>,
    /// Which of the folders this job made there. All that is in such a one came with it, so Undo can take it back whole. One
    /// that was there already isn't Undo's to touch, only what went into it.
    new_folders: Vec<bool>,
    /// Whether each item's name was free when the job began. Then what goes into its folder needs no look at whether it is
    /// there, if `distinct_roots` too.
    fresh: Vec<bool>,
    /// Whether no two items go to one name.
    distinct_roots: bool,
    /// Whether each item of a move is on the drive it goes to: then its files only need a rename.
    within_drive: Vec<bool>,
    /// The files of each item that were renamed to where they go.
    renamed: Vec<Vec<(PathBuf, PathBuf)>>,
    /// The copies made of each item, with their originals.
    created: Vec<Vec<(PathBuf, PathBuf)>>,
    /// Those of them that are whole (and checked): a move's originals to delete.
    copied_from: Vec<Vec<Whole>>,
    /// Whether a move took anything of each item away from where it was.
    went: Vec<bool>,
    /// Whether anything was made there: nothing is before the names are settled and there is room.
    pub(super) begun: bool,
    copies: Copies,
    done: Arc<AtomicU64>,
    /// What the plan couldn't read or left out: the paths among the job's failures when the work began.
    unread: HashSet<String>,
}

impl<'a> Work<'a> {
    /// The work of `job`: `sources` that are copied by `steps` into `folders`.
    pub(super) fn new(
        job: &'a Job,
        sources: Vec<PathBuf>,
        steps: Vec<Step>,
        folders: Vec<(PathBuf, PathBuf)>,
    ) -> Work<'a> {
        let dest = job.dest.clone();
        let (kind, verify, unread) = {
            let view = job.view();
            let unread = view.errors.iter().map(|failure| failure.path.clone());
            (view.kind, view.verify, unread.collect())
        };
        // The roots are compared as text without case, as Windows compares names. Two names that differ only in an unpaired
        // surrogate read alike, which only costs the looks.
        let mut seen = HashSet::with_capacity(sources.len());
        let distinct_roots = sources
            .iter()
            .all(|source| seen.insert(into_text(item_root(&dest, source)).to_lowercase()));
        Work {
            job,
            kind,
            verify,
            fresh: sources.iter().map(|source| !is_taken(&dest, source)).collect(),
            distinct_roots,
            within_drive: match kind {
                JobKind::Move => within_drive(&sources, &dest),
                JobKind::Copy => vec![false; sources.len()],
            },
            renamed: vec![Vec::new(); sources.len()],
            new_folders: vec![false; folders.len()],
            created: vec![Vec::new(); sources.len()],
            copied_from: sources.iter().map(|_| Vec::new()).collect(),
            went: vec![false; sources.len()],
            begun: false,
            copies: Copies::default(),
            done: Arc::new(AtomicU64::new(0)),
            unread,
            dest,
            sources,
            steps,
            folders,
        }
    }

    /// Ends the job, which may have been `stopped`. Before the job says it ended, the copies get their marks, so what shows
    /// them next shows their marks, and each item whose marks didn't come along is among its failures, once.
    fn end(&self, stopped: bool) {
        self.copies.carry();
        tell_left(self.job, self.kind, &self.copies.take_left());
        self.count_items();
        let state = if stopped { JobState::Cancelled } else { ended(self.job) };
        finish(self.job, state);
    }

    /// Whether each item has files in it, or is one.
    fn has_files(&self) -> Vec<bool> {
        let mut has_files = vec![false; self.sources.len()];
        for step in &self.steps {
            has_files[step.item] = true;
        }
        has_files
    }

    /// Counts the items that no whole copy was made of, and those that a move copied and took nothing of away.
    pub(super) fn count_items(&self) {
        let has_files = self.has_files();
        let (mut left_out, mut stayed) = (0, 0);
        for (i, source) in self.sources.iter().enumerate().filter(|(i, _)| !self.went[*i]) {
            let is_made = if has_files[i] {
                // A move leaves the original of a copy that has gone.
                let is_there = |copy: &Whole| self.kind == JobKind::Copy || exact_path(&copy.file.1).is_file();
                self.copied_from[i].iter().any(is_there)
            } else {
                // An empty folder. One that can't be read is made there too.
                self.begun
                    && !self.unread.contains(&into_text(source))
                    && exact_path(&item_root(&self.dest, source)).is_dir()
            };
            match (is_made, self.kind) {
                (true, JobKind::Copy) => {}
                (true, JobKind::Move) => stayed += 1,
                (false, _) => left_out += 1,
            }
        }
        self.job.set(|v| (v.left_out, v.stayed) = (left_out, stayed));
    }

    /// Makes the folders that aren't there yet, and notes which those were. Looked at only now: a question may have stood for
    /// an hour, and what somebody else made there meanwhile isn't Undo's to take back.
    fn make_folders(&mut self) {
        let make = |(from, to): &(PathBuf, PathBuf)| {
            make_folder(from, to).unwrap_or_else(|e| {
                let failure = Failure::not_done(into_text(to), crate::fsx::describe(&e));
                self.job.set(|v| v.errors.push(failure));
                false
            })
        };
        self.new_folders = self.folders.iter().map(make).collect();
    }

    /// Asks about the names that are taken: the files left to copy, each with where it goes, and the room they need. None
    /// when the job was cancelled.
    pub(super) fn ask_names(&self) -> Option<Settled> {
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
        let mut files: Vec<ToCopy> = Vec::with_capacity(steps.len());
        // The names this job has handed out so far: nothing is copied yet, so the disk doesn't hold them.
        let mut planned: HashSet<String> = HashSet::with_capacity(steps.len());
        let mut replaces_its_own = false;
        for (index, step) in steps.iter().enumerate() {
            if !job.hold() {
                return None;
            }
            let mut to = step.to.clone();
            let (mut room, mut replace) = (step.size, false);
            let taken = planned.contains(&key(&to));
            if !(self.distinct_roots && self.fresh[step.item]) && (exact_path(&to).exists() || taken) {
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
                    Some(Answer::Replace) => {
                        let there = std::fs::metadata(exact_path(&to));
                        room = room.saturating_sub(there.map_or(0, |there| there.len()));
                        replace = true;
                        replaces_its_own |= taken;
                    }
                }
            }
            planned.insert(key(&to));
            if self.within_drive[step.item] && !replace {
                room = 0;
            }
            files.push(ToCopy {
                step: index,
                to,
                replace,
                room,
            });
        }
        if replaces_its_own {
            // Of the items of one name only the last to replace it is copied. The others stay where they are.
            let mut names = HashSet::with_capacity(files.len());
            files.reverse();
            files.retain(|file| {
                let is_last = names.insert(key(&file.to));
                if !is_last {
                    leave_out(steps[file.step].size, None);
                }
                is_last
            });
            files.reverse();
        }
        Some(Settled(files))
    }

    /// Renames each file of a move that stays on its drive and goes over no other one, at once. Gives those left to copy: the
    /// others, and each that Windows can't rename or give the rights of its new folder.
    pub(super) fn rename_files(&mut self, files: Settled) -> Settled {
        let mut folders: HashMap<PathBuf, Option<FolderRights>> = HashMap::new();
        let mut left = Vec::new();
        // The renamed files whose marks are still to go along, as in `move_within_drive`.
        let mut moved: Vec<(String, String)> = Vec::new();
        for file in files.0 {
            if moved.len() == MARKS_AT_ONCE || self.job.is_interrupted() {
                let moved = std::mem::take(&mut moved);
                self.copies.keep_left(carry_files(&moved, Transfer::Move));
            }
            let step = &self.steps[file.step];
            if file.replace || !self.within_drive[step.item] || !self.job.hold() {
                left.push(file);
                continue;
            }
            let folder = file.to.parent().unwrap_or(&self.dest);
            let rights = folders.entry(folder.to_path_buf());
            let rights = rights.or_insert_with_key(|folder| FolderRights::of(folder).ok());
            if let Err(error) = rename_into(&step.from, &file.to, rights.as_ref()) {
                if error.kind() == ErrorKind::CrossesDevices {
                    // Two shares of one drive look like one, and there can be thousands of files to try.
                    self.within_drive.fill(false);
                }
                left.push(file);
                continue;
            }
            self.job.set(|v| {
                v.renamed += 1;
                v.files -= 1;
                v.bytes -= step.size;
            });
            moved.push((into_text(&step.from), into_text(&file.to)));
            self.renamed[step.item].push((step.from.clone(), file.to));
        }
        self.copies.keep_left(carry_files(&moved, Transfer::Move));
        for file in left.iter_mut().filter(|file| !file.replace) {
            file.room = self.steps[file.step].size;
        }
        Settled(left)
    }

    /// Copies the small files, several at a time. False when the job was stopped: what was copied by then is noted too.
    fn copy_small(&mut self, small: &[ToCopy]) -> bool {
        let progress = SmallProgress::new(self.job, &self.done);
        let stopped = AtomicBool::new(false);
        let next = AtomicUsize::new(0);
        let workers = small_workers(small.len());
        // Per worker: which small files it copied.
        let made: Vec<Vec<SmallCopy>> = std::thread::scope(|scope| {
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
        let mut ordered: Vec<SmallCopy> = made.into_iter().flatten().collect();
        ordered.sort_unstable_by_key(|copy| copy.at);
        for SmallCopy { at, good, was } in ordered {
            let file = &small[at];
            let step = &self.steps[file.step];
            let file = (step.from.clone(), file.to.clone());
            self.created[step.item].push(file.clone());
            if good {
                self.copied_from[step.item].push(Whole { file, was });
            }
        }
        !stopped.load(Ordering::SeqCst)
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

    /// What the original at `from` is like before it is copied, for a move to tell by it whether it is still that.
    fn as_it_is(&self, from: &Path) -> Option<Fingerprint> {
        (self.kind == JobKind::Move).then(|| fingerprint(from)).flatten()
    }

    /// One of the small files' workers: copies the next file of `small` until none is left or the job stops. Returns
    /// the files it copied.
    fn copy_small_files(
        &self,
        small: &[ToCopy],
        next: &AtomicUsize,
        stopped: &AtomicBool,
        progress: &SmallProgress<'_>,
    ) -> Vec<SmallCopy> {
        let (job, verify) = (self.job, self.verify);
        let (steps, copies, done) = (&self.steps, &self.copies, &self.done);
        let mut mine: Vec<SmallCopy> = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(ToCopy { step, to, replace, .. }) = small.get(at) else {
                break;
            };
            #[cfg(test)]
            {
                assert!(!is_named(to, "glint-test-panic-on-purpose.bin"), "on purpose");
                cancel_on_purpose(job, to);
            }
            if stopped.load(Ordering::SeqCst) || !job.hold() {
                stopped.store(true, Ordering::SeqCst);
                break;
            }
            let step = &steps[*step];
            let was = self.as_it_is(&step.from);
            match copy_plain(&step.from, to, *replace) {
                Ok(()) => {
                    copies.add(&step.from, to, *replace);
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
                                // The copy is there. Only its check was stopped.
                                mine.push(SmallCopy { at, good: false, was });
                                stopped.store(true, Ordering::SeqCst);
                                break;
                            }
                            Err(e) => {
                                job.set(|v| v.errors.push(unchecked(to, &e)));
                                false
                            }
                        };
                    mine.push(SmallCopy { at, good, was });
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
    fn copy_large(&mut self, large: &[ToCopy]) -> bool {
        let (job, verify) = (self.job, self.verify);
        let (steps, copies, done) = (&self.steps, &self.copies, &self.done);
        // A file that was stopped isn't among those done, so its bytes aren't among theirs.
        let stopped_after = |bytes: u64| {
            done.store(bytes, Ordering::Relaxed);
            job.set(|v| v.bytes_done = bytes);
            false
        };
        for ToCopy { step, to, replace, .. } in large {
            let step = &steps[*step];
            if !job.hold() {
                return false;
            }
            job.set(|v| v.current = Some(into_text(&step.from)));
            let base = done.load(Ordering::Relaxed);
            let was = self.as_it_is(&step.from);
            let result = copy_file(&step.from, to, *replace, job, done, base);
            match result {
                Ok(()) => {
                    copies.add(&step.from, to, *replace);
                    self.created[step.item].push((step.from.clone(), to.clone()));
                    let good = if verify {
                        job.set(|v| {
                            v.state = JobState::Checking;
                            v.checking = (0, step.size.saturating_mul(2));
                        });
                        let began = Instant::now();
                        let checked = same(&step.from, to, job, &|read| {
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
                                job.set(|v| v.errors.push(differs(to)));
                                false
                            }
                            Err(FileError::Cancelled) => return stopped_after(base),
                            Err(e) => {
                                job.set(|v| v.errors.push(unchecked(to, &e)));
                                false
                            }
                        }
                    } else {
                        true
                    };
                    if good {
                        let file = (step.from.clone(), to.clone());
                        self.copied_from[step.item].push(Whole { file, was });
                    }
                    done.store(base + step.size, Ordering::Relaxed);
                }
                Err(FileError::Cancelled) => return stopped_after(base),
                Err(e) => {
                    done.store(base + step.size, Ordering::Relaxed);
                    job.pace_from(base + step.size);
                    let failure = match e {
                        FileError::Copy(e) => copy_failure(&step.from, to, &e),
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

    /// Undo's list of a copy: the folders this job made, each with all that is in it, and any other file by itself.
    fn list_made(&self) {
        self.list(self.created.iter().flatten(), |(_, to)| to, |_| true);
    }

    /// Undo's list of a move: what left where it was, `files` and the `folders` that were left empty (as `key` makes them).
    /// Such a folder goes back whole when this job made it there, any other file by itself. What stayed isn't on the list,
    /// so Undo never puts its copy back over it.
    fn list_left(&self, files: &[&(PathBuf, PathBuf)], folders: &HashSet<String>) {
        // Two folders of one name have one folder there, which is neither's alone.
        let mut shared: HashMap<String, usize> = HashMap::with_capacity(self.folders.len());
        for (_, to) in &self.folders {
            *shared.entry(key(to)).or_default() += 1;
        }
        let left_whole =
            |(from, to): &(PathBuf, PathBuf)| shared.get(&key(to)) == Some(&1) && folders.contains(&key(from));
        // By where it was: an item can be in another one of the job, and leaves once.
        self.list(files.iter().copied(), |(from, _)| from, left_whole);
    }

    /// Puts on Undo's list each folder this job made that `is_whole`, and of `files` those in none of them. What is in what
    /// is told by the path that `by` gives of each.
    fn list<'b>(
        &'b self,
        files: impl Iterator<Item = &'b (PathBuf, PathBuf)>,
        by: fn(&(PathBuf, PathBuf)) -> &PathBuf,
        is_whole: impl Fn(&(PathBuf, PathBuf)) -> bool,
    ) {
        let mut whole: HashSet<String> = HashSet::new();
        let is_in = |whole: &HashSet<String>, path: &Path| {
            let path = key(path);
            let mut above = Path::new(&path).ancestors().filter_map(Path::to_str);
            !whole.is_empty() && above.any(|folder| whole.contains(folder))
        };
        let mut listed = Vec::new();
        // Each folder stands before those in it.
        let new = self
            .folders
            .iter()
            .zip(&self.new_folders)
            .filter(|(_, is_new)| **is_new);
        for (folder, _) in new {
            if !is_in(&whole, by(folder)) && is_whole(folder) {
                whole.insert(key(by(folder)));
                listed.push(folder);
            }
        }
        listed.extend(files.filter(|file| !is_in(&whole, by(file))));
        let listed = listed.into_iter().map(|(from, to)| Made {
            from: into_text(from),
            to: into_text(to),
        });
        self.job.set(|v| v.made.extend(listed));
    }

    /// Gives the folders there the marks of their originals. No copy takes a folder's streams, so they are read and written
    /// (`marks::carry`). One that was there already keeps its own.
    fn mark_folders(&self) {
        let folders = |new: bool| -> Vec<(String, String)> {
            let folders = self.folders.iter().zip(&self.new_folders);
            let folders = folders.filter(|(_, is_new)| **is_new == new);
            // Marks take a path as text.
            folders
                .map(|((from, to), _)| (into_text(from), into_text(to)))
                .collect()
        };
        self.copies.keep_left(carry(&folders(true), Transfer::Copy));
        self.copies.keep_left(carry_merged(&folders(false)));
    }

    /// Marks the copies, takes the originals of a move away, and lists for Undo what was made or left.
    fn list_made_and_remove_originals(&mut self) {
        let (job, copies, dest) = (self.job, &self.copies, &self.dest);
        // The copies have their marks before an original goes; then the line an original had beside it or on this PC goes
        // with it. Never sooner: a move that is stopped, or a copy that fails its check, leaves the original as it was,
        // marks and all.
        self.mark_folders();
        copies.carry();
        if self.kind == JobKind::Copy {
            return self.list_made();
        }
        let (mut left, mut left_empty) = (Vec::new(), HashSet::new());
        // The files that are items themselves, and the folders that went: what is beside them is written once for them all.
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        let has_files = self.has_files();
        let mut there = There::of_many(self.copied_from.iter().map(Vec::len).sum());
        for (i, source) in self.sources.iter().enumerate() {
            // The originals that were copied (and checked) go, file by file, then the folders left empty; what was skipped
            // or failed stays where it was.
            let root = item_root(dest, source);
            // A link to a folder was left out.
            let is_folder = exact_path(source).is_dir() && !is_link(&exact_path(source));
            let _unwatched = is_folder.then(|| crate::watch::let_go_below(&[into_text(source)]));
            let mut gone = Vec::new();
            for copy @ Whole { file, .. } in &self.copied_from[i] {
                let (from, to) = file;
                match take_original(copy, &mut there) {
                    Ok(()) => {
                        left.push(file);
                        gone.push((into_text(from), into_text(to)));
                    }
                    Err(why) => job.set(|v| v.errors.push(Failure::not_done(into_text(from), why))),
                }
            }
            if is_folder {
                copies.keep_left(carry_files(&gone, Transfer::Move));
            } else {
                files.extend_from_slice(&gone);
            }
            // What was renamed has its marks there already.
            left.extend(&self.renamed[i]);
            let renamed = self.renamed[i].iter();
            gone.extend(renamed.map(|(from, to)| (into_text(from), into_text(to))));
            // One of whose files none went stays as it was, with the empty folders in it: it was copied, not moved.
            let is_going = !gone.is_empty() || !has_files[i];
            if is_folder && is_going {
                let came = copies.came(source);
                let (mut emptied, mut held) = (Vec::new(), Vec::new());
                remove_empty(source, &root, came, &mut emptied, &mut held);
                let held = held
                    .iter()
                    .map(|(folder, error)| Failure::not_done(into_text(folder), stays(error)));
                job.set(|v| v.errors.extend(held));
                left_empty.extend(emptied.iter().map(|(from, _)| key(from)));
                if came {
                    folders.extend(emptied.iter().map(|(from, _)| into_text(from)));
                }
                if emptied.last().is_some_and(|(from, _)| from == source) {
                    // It stands for all that was in it, but for what has another name there.
                    gone.retain(|(from, to)| base_name(from) != base_name(to));
                    emptied.drain(..emptied.len() - 1);
                }
                gone.extend(emptied.iter().map(|(from, to)| (into_text(from), into_text(to))));
            }
            self.went[i] = !gone.is_empty();
            let went = gone.into_iter().map(|(from, to)| Made { from, to });
            job.set(|v| v.went.extend(went));
            // The next item can take long. A tab in this folder is not to find it gone meanwhile.
            if is_folder {
                tell_soon();
            }
        }
        copies.keep_left(carry_files(&files, Transfer::Move));
        take_lines(folders);
        let has_copied = job.view().went.is_empty();
        if has_copied {
            self.list_made();
        } else {
            self.list_left(&left, &left_empty);
        }
    }
}

/// Deletes the original of `copy`, when both are as they were once it was copied. `there` tells of the copies.
///
/// # Errors
///
/// Why it stays, in the interface's language.
fn take_original(copy: &Whole, there: &mut There) -> Result<(), String> {
    let (from, to) = &copy.file;
    let now = fingerprint(from);
    if now.is_some() && now != copy.was {
        // For translators: after the name of a file that was to be moved.
        return Err(said(english!("It was changed after it was copied, so it stays"), &[]));
    }
    let size = match now {
        Some(Fingerprint::File { size, .. }) => Some(size),
        _ => None,
    };
    if !there.has(to, size) {
        return Err(said(
            // For translators: after the name of a file that was to be moved.
            english!("Its copy isn't there any more or was changed, so it stays"),
            &[],
        ));
    }
    std::fs::remove_file(exact_path(from)).map_err(|error| stays(&error))
}

/// Why an original that was copied is still there: Windows' `error`.
fn stays(error: &io::Error) -> String {
    said(
        english!("Copied, but the original couldn't go: {error}"),
        &[("error", &crate::fsx::words(error))],
    )
}

/// What is there where the copies went. Asked one by one, thousands of them on another computer take as long as their
/// originals took to copy, so a folder that many went into is listed.
struct There {
    many: bool,
    /// The folder that was listed last, and the size of each file in it.
    folder: PathBuf,
    sizes: HashMap<OsString, u64>,
}

impl There {
    /// For asking about `copies` files, folder by folder.
    fn of_many(copies: usize) -> Self {
        There {
            many: copies > 100,
            folder: PathBuf::new(),
            sizes: HashMap::new(),
        }
    }

    /// Whether a file is at `path`, one of `size` if that is known.
    fn has(&mut self, path: &Path, size: Option<u64>) -> bool {
        if self.many
            && let (Some(folder), Some(name)) = (path.parent(), path.file_name())
        {
            if self.folder != folder {
                let listed = crate::fsx::read_dir(folder).unwrap_or_default();
                let files = listed.into_iter().filter(|entry| !entry.dir);
                self.sizes = files.map(|entry| (entry.name, entry.size)).collect();
                self.folder = folder.to_path_buf();
            }
            if size.is_some() && self.sizes.get(name).copied() == size {
                return true;
            }
        }
        // A server can list a file under a name that is written in another way.
        match fingerprint(path) {
            Some(Fingerprint::File { size: is, .. }) => size.is_none_or(|size| size == is),
            _ => false,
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
    new: Mutex<NewCopies>,
    /// The items whose marks didn't come along, for the job to tell when it ends.
    left: Mutex<Vec<Uncarried>>,
}

/// The copies whose marks are still to go along.
#[derive(Default)]
struct NewCopies {
    /// Each behind its original.
    pairs: Vec<(String, String)>,
    /// Those that replaced a file.
    replaced: Vec<String>,
}

/// How many items' marks are carried at once.
pub(super) const MARKS_AT_ONCE: usize = 512;

impl Copies {
    fn add(&self, from: &Path, to: &Path, replaced: bool) {
        let to = into_text(to);
        let is_full = {
            let mut new = self.new.lock().unwrap_or_else(PoisonError::into_inner);
            if replaced {
                new.replaced.push(to.clone());
            }
            new.pairs.push((into_text(from), to));
            new.pairs.len() >= MARKS_AT_ONCE
        };
        if is_full {
            self.carry();
        }
    }

    fn carry(&self) {
        let NewCopies { pairs, replaced } =
            std::mem::take(&mut *self.new.lock().unwrap_or_else(PoisonError::into_inner));
        if !replaced.is_empty() {
            // The marks there are those of the files that were replaced.
            take_lines(replaced);
        }
        if !pairs.is_empty() {
            self.keep_left(carry_files(&pairs, Transfer::Copy));
        }
    }

    /// Keeps the items whose marks didn't come along.
    fn keep_left(&self, left: Vec<Uncarried>) {
        if !left.is_empty() {
            self.left.lock().unwrap_or_else(PoisonError::into_inner).extend(left);
        }
    }

    /// Whether the marks of `item` and of all that was in it came along, as far as they were carried.
    fn came(&self, item: &Path) -> bool {
        let item = into_text(item);
        let left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        !left.iter().any(|left| Path::new(&left.source).starts_with(&item))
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

/// Removes the empty folders in the folder `from`, from the bottom up, and the folder itself if it ends up empty. Those that
/// went are added to `gone`, each with where it is in `to`, and an empty one that Windows doesn't remove to `held`, as when a
/// program has it open. One that isn't there stays, and so does a link to a folder, with what it points at. When the marks
/// `came` along, one that has only those of what was in it is empty.
fn remove_empty(
    from: &Path,
    to: &Path,
    came: bool,
    gone: &mut Vec<(PathBuf, PathBuf)>,
    held: &mut Vec<(PathBuf, io::Error)>,
) {
    if !exact_path(to).is_dir() {
        return;
    }
    let dir = exact_path(from);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let name = entry.file_name();
                remove_empty(&from.join(&name), &to.join(&name), came, gone, held);
            }
        }
    }
    let mut removed = std::fs::remove_dir(&dir);
    if removed.is_err() && is_left_empty(&dir, came) {
        // Windows doesn't remove a read-only folder.
        clear_read_only(from);
        removed = std::fs::remove_dir(&dir);
        if let Err(error) = removed {
            return held.push((from.to_path_buf(), error));
        }
    }
    if removed.is_ok() {
        gone.push((from.to_path_buf(), to.to_path_buf()));
    }
}

/// Whether nothing is left in the folder `dir`. When the marks `came` along, the file that has them beside what was in it is
/// done with, and goes.
fn is_left_empty(dir: &Path, came: bool) -> bool {
    let Ok(left) = std::fs::read_dir(dir) else {
        return false;
    };
    let mut left = left.flatten();
    match (left.next(), left.next()) {
        (None, _) => true,
        (Some(only), None) if only.file_name().eq_ignore_ascii_case(BESIDE_NAME) => {
            // A line that Glint can't read, another program's say, went nowhere.
            if came && crate::marks::beside::read(dir).is_some_and(|marks| marks.refused == 0) {
                crate::fsx::tidy(std::fs::remove_file(only.path()));
            }
            true
        }
        _ => false,
    }
}

/// Files under this size are copied several at a time.
pub(super) const SMALL_FILE: u64 = 1 << 20;
/// How often (ms) the small files' workers bring the job's view and the app up to date.
const TELL_EVERY_MS: u64 = 75;
#[cfg(test)]
thread_local! {
    /// Tests: how many workers the small files get (0: as usual), as a test can't hand it to the run. It is the thread's, for
    /// the jobs of the tests beside it.
    pub(super) static FORCE_WORKERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Tests: whether a move is as one to another drive, where nothing can be renamed.
    pub(super) static TO_ANOTHER_DRIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tests: what somebody does once a move has copied everything, before the originals go.
    pub(super) static ONCE_COPIED: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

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
    let workers = match FORCE_WORKERS.get() {
        0 => workers,
        n => n,
    };
    workers
}
