//! What a file action (Convert to UTF-8) is made of: a list of jobs, a job being some files in, made by the
//! action's own code (a tool's process, or Rust) into a hidden work folder beside its first file, a few
//! jobs at a time. Then what each job made is placed: next to its files with a suffix after the name,
//! into a folder there, or in their place, the files it replaces recycled together first. The report says
//! what was made and where the originals went in the Recycle Bin, so the UI takes it all back as one step,
//! and what failed and why.
//!
//! Tools run through `run_tool`: no console window, inside a Windows job (so they end with Glint, however
//! it ends), stopped at once when the action is, their output read a line at a time for progress.

use crate::marks::carry::Uncarried;
use crate::{fsx, said};
use glint_model::english;
use glint_model::i18n::{Separator, join};
use glint_model::marks::Marks;
use glint_model::paths::into_text;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Why an action couldn't start, said in the interface's language.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The suffix has a character a file name can't hold.
    #[error("{}", said(english!("“{suffix}” can't be part of a file name"), &[("suffix", .0.as_str())]))]
    BadSuffix(String),
    /// The folder name has a character a folder name can't hold, or is empty.
    #[error("{}", said(english!("“{name}” can't be a folder's name"), &[("name", .0.as_str())]))]
    BadFolder(String),
    /// A job has no input files.
    #[error("{}", said(english!("A job has no files"), &[]))]
    NoFiles,
}

/// Why a job made nothing. The report has the text, in the interface's language.
#[derive(Debug, thiserror::Error)]
enum JobError<E> {
    /// The work folder couldn't be made.
    #[error(transparent)]
    Folder(io::Error),
    /// The action's own code failed: its error, which says why in the interface's language ([`run`]).
    #[error(transparent)]
    Make(E),
    /// The action's code ended without making anything.
    #[error("{}", said(english!("Nothing was made"), &[]))]
    Nothing,
}

/// Why a file that was made couldn't be put in its place.
#[derive(Debug, thiserror::Error)]
pub enum PlaceError {
    /// The folder for the made file couldn't be created.
    #[error("{}: {error}", folder.display())]
    Folder {
        /// The folder that couldn't be made.
        folder: PathBuf,
        /// Why it couldn't.
        error: io::Error,
    },
    /// The made file couldn't be put in its place.
    #[error(transparent)]
    File(#[from] fsx::Error),
}

/// Why a tool's run failed, said in the interface's language. What the tool printed and what Windows says go in as
/// they were given.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// The action was stopped, which is never shown.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// Windows couldn't start the tool.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", .name.as_str()), ("error", &.error.to_string())]))]
    Start {
        /// The tool's name.
        name: String,
        /// Why Windows couldn't start it.
        error: io::Error,
    },
    /// The tool's output pipe wasn't there. Holds the tool's name.
    #[error("{}", said(english!("{name} has no output"), &[("name", .0.as_str())]))]
    NoOutput(String),
    /// The tool ended with a failure, and what it printed says why.
    #[error("{}", said(english!("{name} stopped: {words}"), &[("name", .name.as_str()), ("words", .words.as_str())]))]
    Said {
        /// The tool's name.
        name: String,
        /// One or two of the lines it printed, as it printed them.
        words: String,
    },
    /// The tool ended with a failure code and printed nothing more to say why.
    #[error("{}", said(english!("{name} stopped with exit code {code}"), &[("name", .name.as_str()), ("code", &.code.to_string())]))]
    Exit {
        /// The tool's name.
        name: String,
        /// Its exit code, or -1 when it gave none.
        code: i32,
    },
    /// The tool's output couldn't be read.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Where what's made goes.
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Output {
    /// Next to the job's first file, the name made with `suffix` after it.
    Beside {
        /// Put after the name, before the extension. Empty adds nothing.
        suffix: String,
    },
    /// Into a folder of this name next to the job's first file.
    Folder {
        /// The folder's name.
        name: String,
    },
    /// In the files' place, the files recycled.
    Replace,
}

/// How far an action is: jobs done of all, the one just finished, and how far the job under way is (0 to
/// 1, for long ones such as a video; 0 when unknown).
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// Jobs finished, counting failed ones.
    pub done: usize,
    /// Jobs in the action.
    pub total: usize,
    /// The first input file of the job that finished last.
    pub current: String,
    /// How far the job under way has come, from 0 to 1. 0 when it doesn't say.
    pub part: f32,
}

/// A file taken out of the way, and where it went in the Recycle Bin.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Recycled {
    /// The file's path before it was recycled.
    pub path: String,
    /// Where it is in the Recycle Bin.
    pub bin: String,
}

/// What an action did.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Every file made, where it went.
    pub made: Vec<String>,
    /// The files that were replaced, and where each went in the Recycle Bin.
    pub recycled: Vec<Recycled>,
    /// Each job that failed (by its first file), and why.
    pub failed: Vec<(String, String)>,
    /// The files made whose marks couldn't be kept, by path, and why. The file itself was made, so this is no
    /// failure of the job.
    pub marks_left: Vec<(String, String)>,
    /// The size in bytes of the files that the jobs that worked were given.
    pub before: u64,
    /// The size in bytes of what those jobs made.
    pub after: u64,
    /// Whether the action was stopped before it finished.
    pub stopped: bool,
    /// How long the action took, in milliseconds.
    pub elapsed_ms: f64,
}

/// A job: the files it works on (the first decides where what's made goes).
#[derive(Clone, Debug)]
pub struct Job {
    /// The files the job works on. The first decides where what is made goes.
    pub inputs: Vec<PathBuf>,
}

impl Job {
    /// A job of one file.
    pub fn one(path: impl Into<PathBuf>) -> Self {
        Job {
            inputs: vec![path.into()],
        }
    }

    fn first(&self) -> &Path {
        &self.inputs[0]
    }
}

/// A name Windows takes for a file or a folder (`suffix` may be empty).
#[must_use]
pub fn valid_name(name: &str, empty: bool) -> bool {
    (empty || !name.trim().is_empty())
        && !name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        && !name.ends_with(['.', ' '])
}

/// Checks `output`'s names before anything starts.
///
/// # Errors
///
/// When `output`'s suffix or folder name isn't a name Windows accepts ([`Error::BadSuffix`], [`Error::BadFolder`]).
pub fn check(output: &Output) -> Result<(), Error> {
    match output {
        Output::Beside { suffix } if !valid_name(suffix, true) => Err(Error::BadSuffix(suffix.clone())),
        Output::Folder { name } if !valid_name(name, false) => Err(Error::BadFolder(name.clone())),
        _ => Ok(()),
    }
}

/// The folder and name a file made as `made` goes to (made free with " (2)" and so on when placed).
pub fn destination(first: &Path, made: &Path, output: &Output) -> (PathBuf, OsString) {
    let folder = first.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = made.file_name().unwrap_or_default();
    match output {
        Output::Beside { suffix } if !suffix.is_empty() => (folder, fsx::before_extension(name, suffix)),
        Output::Beside { .. } | Output::Replace => (folder, name.to_os_string()),
        Output::Folder { name: sub } => (folder.join(sub), name.to_os_string()),
    }
}

/// Puts `made` at `folder\name`, or at "name (2)" and so on when that's taken: where it went.
///
/// # Errors
///
/// When `folder` can't be created, no free name can be made in it, or `made` can be neither renamed nor copied there.
pub fn place(made: &Path, folder: &Path, name: &OsStr) -> Result<PathBuf, PlaceError> {
    place_with(made, folder, name, |from, to| fs::copy(from, to))
}

/// [`place`], with `copy` doing the fallback for a rename across drives.
///
/// # Errors
///
/// As [`place`].
fn place_with(
    made: &Path,
    folder: &Path,
    name: &OsStr,
    copy: impl FnOnce(&Path, &Path) -> io::Result<u64>,
) -> Result<PathBuf, PlaceError> {
    fs::create_dir_all(folder).map_err(|error| PlaceError::Folder {
        folder: folder.to_path_buf(),
        error,
    })?;
    // A file of the name, made new (so nothing's overwritten), that the rename then replaces.
    let to = fsx::create_numbered_in(folder, name, fsx::NewItem::File)?;
    if fs::rename(made, &to).is_err() {
        fsx::tidy(fs::remove_file(&to));
        // Another drive than the work folder's (it never is, but a link may say so): copy instead.
        return match copy(made, &to) {
            Ok(_) => {
                fsx::tidy(fs::remove_file(made));
                Ok(to)
            }
            Err(copy_error) => {
                // A copy cut short leaves part of the file under the name meant for the whole one.
                fsx::tidy(fs::remove_file(&to));
                Err(fsx::Error::File(copy_error).into())
            }
        };
    }
    Ok(to)
}

/// The hidden work folder beside `first`, for this action.
fn work_of(first: &Path, tag: &str) -> PathBuf {
    first
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".glint-{tag}-{}", std::process::id()))
}

/// What one job made (by its index), or why it didn't.
type Made<E> = (usize, Result<Vec<PathBuf>, JobError<E>>);

/// How a run goes.
#[derive(Debug)]
pub struct Batch<'a> {
    /// The window that owns what Windows asks (the Recycle Bin's dialogs).
    pub owner: isize,
    /// Names the work folders.
    pub tag: &'a str,
    /// How many jobs are made at a time.
    pub at_once: usize,
    /// Stops the run (leaving the files as they were) once set.
    pub stop: &'a AtomicBool,
}

/// Runs `jobs` as `batch` says, each made by `make(job, part, work)` into `work` (a folder of its own; `part`
/// reports how far the job is), then placed as `output` says. Why a job failed goes in the report as `make`'s error
/// says it, so `E` says it in the interface's language.
///
/// # Errors
///
/// When `output`'s names aren't valid (see [`check`]) or a job has no files.
pub fn run<E, F>(
    batch: &Batch<'_>,
    jobs: &[Job],
    output: &Output,
    progress: &(dyn Fn(Progress) + Sync),
    make: F,
) -> Result<Report, Error>
where
    E: Display + Send,
    F: Fn(&Job, &(dyn Fn(f32) + Sync), &Path) -> Result<Vec<PathBuf>, E> + Sync,
{
    let started = Instant::now();
    check(output)?;
    if jobs.iter().any(|j| j.inputs.is_empty()) {
        return Err(Error::NoFiles);
    }
    let Batch {
        owner,
        tag,
        at_once,
        stop,
    } = *batch;
    let results = make_all(tag, jobs, at_once, stop, progress, make);
    let mut report = Report {
        stopped: stop.load(Ordering::SeqCst),
        ..Report::default()
    };
    let kept_work = if *output == Output::Replace {
        // Until each result is in its place, which can be an original's.
        let mut freed = Vec::new();
        let mut recycle = |originals: &[PathBuf]| -> RecycledTo {
            // The window's previews know a path as text.
            let originals_text: Vec<_> = originals.iter().map(into_text).collect();
            freed.push(crate::host::previews::release(&originals_text));
            crate::shell::recycle(owner, originals.to_vec())
                .map(|performed| {
                    performed
                        .items
                        .into_iter()
                        .filter_map(|item| Some((item.from, item.to?)))
                        .collect()
                })
                .unwrap_or_default()
        };
        replace_results(
            jobs,
            results,
            tag,
            &mut recycle,
            &mut report,
            &crate::marks::carry::given,
        )
    } else {
        place_results(jobs, results, output, &mut report);
        BTreeSet::new()
    };
    // Sizes of what was replaced come from the Recycle Bin's copies.
    if *output == Output::Replace {
        report.before = report
            .recycled
            .iter()
            .map(|r| fs::metadata(&r.bin).map_or(0, |m| m.len()))
            .sum();
    }
    for work in jobs.iter().map(|j| work_of(j.first(), tag)).collect::<BTreeSet<_>>() {
        // A made file that couldn't be placed stays in its work folder rather than being deleted with it.
        if !kept_work.contains(&work) {
            fsx::tidy(fs::remove_dir_all(work));
        }
    }
    report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(report)
}

/// Makes every job on up to `at_once` threads and returns the results in job order.
fn make_all<E, F>(
    tag: &str,
    jobs: &[Job],
    at_once: usize,
    stop: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
    make: F,
) -> Vec<Made<E>>
where
    E: Display + Send,
    F: Fn(&Job, &(dyn Fn(f32) + Sync), &Path) -> Result<Vec<PathBuf>, E> + Sync,
{
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Made<E>>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..at_once.max(1).min(jobs.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(job) = jobs.get(i) else { break };
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let work = work_of(job.first(), tag);
                    if fs::create_dir_all(&work).is_ok() {
                        hide(&work);
                    }
                    let own = work.join(i.to_string());
                    // Shown in the window's progress.
                    let current = into_text(job.first().file_name().unwrap_or_default());
                    let part = |p: f32| {
                        progress(Progress {
                            done: done.load(Ordering::SeqCst),
                            total: jobs.len(),
                            current: current.clone(),
                            part: p.clamp(0.0, 1.0),
                        });
                    };
                    let outcome = fs::create_dir_all(&own)
                        .map_err(JobError::Folder)
                        .and_then(|()| make(job, &part, &own).map_err(JobError::Make))
                        .and_then(|files| {
                            if files.is_empty() {
                                Err(JobError::Nothing)
                            } else {
                                Ok(files)
                            }
                        });
                    results
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push((i, outcome));
                    progress(Progress {
                        done: done.fetch_add(1, Ordering::SeqCst) + 1,
                        total: jobs.len(),
                        current: current.clone(),
                        part: 0.0,
                    });
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    results.sort_by_key(|(i, _)| *i);
    results
}

/// What one recycling did: each original that went, and where in the Recycle Bin.
type RecycledTo = Vec<(PathBuf, PathBuf)>;

/// Places what each job made beside its files and recycles the job's originals. Returns the work folders
/// that still hold an unplaced made file. `give` hands a made file the marks of the original it replaces.
fn replace_results<E: Display>(
    jobs: &[Job],
    results: Vec<Made<E>>,
    tag: &str,
    recycle: &mut dyn FnMut(&[PathBuf]) -> RecycledTo,
    report: &mut Report,
    give: &dyn Fn(&str, &Marks) -> Vec<Uncarried>,
) -> BTreeSet<PathBuf> {
    let mut kept_work = BTreeSet::new();
    for (i, made) in results {
        let job = &jobs[i];
        // The report is the window's, and its paths are text.
        let first = into_text(job.first());
        let files = match made {
            Ok(files) => files,
            Err(why) => {
                report.failed.push((first, why.to_string()));
                continue;
            }
        };
        // The marks of a single original, for the file that takes its place.
        let marks = match job.inputs.as_slice() {
            [only] => {
                let marks = crate::marks::carry::taken(&into_text(only));
                (!marks.is_empty()).then_some(marks)
            }
            _ => None,
        };
        let mut placed = Vec::new();
        let mut failure = None;
        for file in &files {
            let (folder, name) = destination(job.first(), file, &Output::Replace);
            let wanted = folder.join(&name);
            match place(file, &folder, &name) {
                Ok(to) => placed.push((to, wanted)),
                Err(why) => {
                    failure = Some(why);
                    break;
                }
            }
        }
        if failure.is_none() {
            // Every output of the job is beside the originals now, so the originals may go.
            let recycled = recycle(&job.inputs);
            report.recycled.extend(recycled.iter().map(|(path, bin)| Recycled {
                path: into_text(path),
                bin: into_text(bin),
            }));
        } else {
            kept_work.insert(work_of(job.first(), tag));
        }
        let was_recycled = report.recycled.iter().any(|r| r.path.eq_ignore_ascii_case(&first));
        for (to, wanted) in placed {
            // The original is gone now: a result meant for its name takes it.
            let to = if to != wanted && !wanted.exists() {
                fs::rename(&to, &wanted).map_or(to, |()| wanted)
            } else {
                to
            };
            if was_recycled && let Some(marks) = &marks {
                for left in give(&into_text(&to), marks) {
                    report.marks_left.push((left.source, left.why.to_string()));
                }
            }
            report.after += fs::metadata(&to).map_or(0, |m| m.len());
            report.made.push(into_text(&to));
        }
        if let Some(why) = failure {
            report.failed.push((first, why.to_string()));
        }
    }
    kept_work
}

/// Moves what each job made to where `output` says, and records the outcome in `report`.
fn place_results<E: Display>(jobs: &[Job], results: Vec<Made<E>>, output: &Output, report: &mut Report) {
    for (i, made) in results {
        let job = &jobs[i];
        // The report is the window's, and its paths are text.
        let first = into_text(job.first());
        match made {
            Ok(files) => {
                let mut placed = Vec::new();
                let mut failure = None;
                for file in &files {
                    let (folder, name) = destination(job.first(), file, output);
                    match place(file, &folder, &name) {
                        Ok(to) => placed.push(to),
                        Err(why) => {
                            failure = Some(why);
                            break;
                        }
                    }
                }
                // A file in the original's place, once the original is in the Recycle Bin, has its marks.
                report.after += placed
                    .iter()
                    .map(|p| fs::metadata(p).map_or(0, |m| m.len()))
                    .sum::<u64>();
                report.before += job
                    .inputs
                    .iter()
                    .map(|p| fs::metadata(p).map_or(0, |m| m.len()))
                    .sum::<u64>();
                report.made.extend(placed.into_iter().map(into_text));
                if let Some(why) = failure {
                    report.failed.push((first, why.to_string()));
                }
            }
            Err(why) => report.failed.push((first, why.to_string())),
        }
    }
}

/// Runs `command` without a console window, in a job that ends it with Glint, until it ends or `stop`
/// is set ([`ToolError::Cancelled`]). Each line of its standard output goes to `on_line`. Why a tool failed is said in its
/// own words (`why_it_failed`).
///
/// # Errors
///
/// When the tool can't be started or its output can't be read, when `stop` is set ([`ToolError::Cancelled`]), or when
/// it ends with an error.
pub fn run_tool(
    mut command: Command,
    name: &str,
    stop: &AtomicBool,
    mut on_line: impl FnMut(&str),
) -> Result<(), ToolError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::proc::no_window(&mut command);
    let mut child = command.spawn().map_err(|error| ToolError::Start {
        name: name.to_string(),
        error,
    })?;
    let job = glint_win::job_objects::Job::ending().ok();
    if let Some(job) = &job {
        let _ = job.assign(&child);
    }
    let no_output = || ToolError::NoOutput(name.to_string());
    let mut stderr = child.stderr.take().ok_or_else(no_output)?;
    let errors = crate::named_thread("tool-stderr", move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let stdout = child.stdout.take().ok_or_else(no_output)?;
    let (lines_tx, lines_rx) = std::sync::mpsc::channel::<String>();
    let reader = crate::named_thread("tool-stdout", move || {
        for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            if lines_tx
                .send(String::from_utf8_lossy(&line).trim_end_matches('\r').to_string())
                .is_err()
            {
                break;
            }
        }
    });
    let mut out = String::new();
    let status = loop {
        while let Ok(line) = lines_rx.try_recv() {
            on_line(&line);
            out.push_str(&line);
            out.push('\n');
        }
        if stop.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ToolError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if let Ok(line) = lines_rx.recv_timeout(Duration::from_millis(20)) {
                    on_line(&line);
                    out.push_str(&line);
                    out.push('\n');
                }
            }
            Err(e) => return Err(e.into()),
        }
    };
    let _ = reader.join();
    for line in lines_rx.try_iter() {
        on_line(&line);
        out.push_str(&line);
        out.push('\n');
    }
    let stderr = errors.join().unwrap_or_default();
    if !status.success() {
        let words = why_it_failed(&stderr, &out);
        return Err(if words.is_empty() {
            ToolError::Exit {
                name: name.to_string(),
                code: status.code().unwrap_or(-1),
            }
        } else {
            ToolError::Said {
                name: name.to_string(),
                words,
            }
        });
    }
    Ok(())
}

/// What a tool that failed says of it. Of its error output that is the first line, which says what went wrong, and the last
/// one, which says how it ended: FFmpeg writes up to ten lines about one fault, and those between only say what followed
/// from it. A tool without a word there has said it in the last two lines of its standard output.
fn why_it_failed(errors: &str, output: &str) -> String {
    let lines = |text| -> Vec<&str> { str::lines(text).map(str::trim).filter(|l| !l.is_empty()).collect() };
    let (errors, output) = (lines(errors), lines(output));
    match errors.as_slice() {
        [first, .., last] => join(&[*first, *last], Separator::Dot),
        [only] => (*only).to_string(),
        [] => join(&output[output.len().saturating_sub(2)..], Separator::Dot),
    }
}

/// Hides a work folder, which only lasts as long as its action, or a folder's sidecar before it takes its name.
pub fn hide(folder: &Path) {
    fsx::unreported(
        glint_win::files::set_attributes(folder, glint_model::entries::attr::HIDDEN),
        fsx::Unreported::Cosmetic,
    );
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;

    #[test]
    fn names_what_it_makes() {
        let first = Path::new(r"C:\Videos\beach.mov");
        let made = Path::new(r"C:\Videos\.glint-media-1\0\beach.mp4");
        assert_eq!(
            destination(
                first,
                made,
                &Output::Beside {
                    suffix: " (small)".into()
                }
            ),
            (PathBuf::from(r"C:\Videos"), "beach (small).mp4".into())
        );
        assert_eq!(
            destination(first, made, &Output::Beside { suffix: String::new() }),
            (PathBuf::from(r"C:\Videos"), "beach.mp4".into())
        );
        assert_eq!(
            destination(
                first,
                made,
                &Output::Folder {
                    name: "Converted".into()
                }
            ),
            (PathBuf::from(r"C:\Videos\Converted"), "beach.mp4".into())
        );
        assert_eq!(
            destination(first, made, &Output::Replace),
            (PathBuf::from(r"C:\Videos"), "beach.mp4".into())
        );
        // A name without an extension keeps the suffix at its end.
        assert_eq!(
            destination(
                first,
                Path::new(r"C:\w\README"),
                &Output::Beside { suffix: "-2".into() }
            )
            .1,
            "README-2"
        );
        assert!(
            check(&Output::Beside { suffix: "a/b".into() }).is_err()
                && check(&Output::Folder { name: " ".into() }).is_err()
                && check(&Output::Replace).is_ok()
        );
    }

    #[test]
    fn a_made_file_that_cannot_be_placed_leaves_its_original_alone() {
        let dir = std::env::temp_dir().join(format!("glint-actions-replace-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join("a.txt");
        fs::write(&original, "old").unwrap();
        let work = dir.join(format!(".glint-test-1-{}", std::process::id()));
        fs::create_dir_all(&work).unwrap();
        let jobs = [Job::one(original.clone())];
        // The made file is gone, so placing it fails.
        let results: Vec<Made<io::Error>> = vec![(0, Ok(vec![work.join("a.txt")]))];
        let mut recycled: Vec<Vec<PathBuf>> = Vec::new();
        let mut report = Report::default();
        let kept = replace_results(
            &jobs,
            results,
            "test-1",
            &mut |originals| {
                recycled.push(originals.to_vec());
                Vec::new()
            },
            &mut report,
            &|_, _| Vec::new(),
        );
        assert!(
            recycled.is_empty(),
            "nothing could be placed, so no original may be recycled: {recycled:?}"
        );
        assert_eq!(report.failed.len(), 1);
        assert!(kept.contains(&work), "the unplaced file's work folder is kept");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_placed_result_takes_the_originals_name_once_it_is_recycled() {
        let dir = std::env::temp_dir().join(format!("glint-actions-take-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join("a.txt");
        fs::write(&original, "old").unwrap();
        let work = dir.join(format!(".glint-test-2-{}", std::process::id()));
        fs::create_dir_all(&work).unwrap();
        let made = work.join("a.txt");
        fs::write(&made, "new").unwrap();
        let bin = dir.join("$Recycle.Bin").join("$Ra.txt");
        fs::create_dir_all(bin.parent().unwrap()).unwrap();
        let jobs = [Job::one(original.clone())];
        let results: Vec<Made<io::Error>> = vec![(0, Ok(vec![made]))];
        let mut report = Report::default();
        let kept = replace_results(
            &jobs,
            results,
            "test-2",
            &mut |originals| {
                let mut moved = Vec::new();
                for path in originals {
                    fs::rename(path, &bin).unwrap();
                    moved.push((path.clone(), bin.clone()));
                }
                moved
            },
            &mut report,
            &|_, _| Vec::new(),
        );
        assert!(kept.is_empty());
        // Placed under a free name while the original was there, then given its name back.
        assert_eq!(fs::read_to_string(&original).unwrap(), "new");
        assert_eq!(report.recycled.len(), 1);
        assert_eq!(report.made, [into_text(&original)]);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A made file takes the marks of the original it replaces, and a refusal goes to `marks_left`, not to
    /// `failed`: the job itself worked.
    #[test]
    fn marks_a_made_file_couldnt_keep_are_reported_apart_from_a_failed_job() {
        let dir = std::env::temp_dir().join(format!("glint-actions-marks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join("a.txt");
        fs::write(&original, "old").unwrap();
        let marks = Marks {
            label: Some("Red".into()),
            ..Marks::default()
        };
        let written = crate::marks::set_many(vec![(into_text(&original), crate::marks::Change::Put(marks))]);
        assert!(written[0].after.is_ok(), "{written:?}");
        let work = dir.join(format!(".glint-test-3-{}", std::process::id()));
        fs::create_dir_all(&work).unwrap();
        let made = work.join("a.txt");
        fs::write(&made, "new").unwrap();
        let bin = dir.join("$Recycle.Bin").join("$Ra.txt");
        fs::create_dir_all(bin.parent().unwrap()).unwrap();
        let jobs = [Job::one(original)];
        let results: Vec<Made<io::Error>> = vec![(0, Ok(vec![made]))];
        let mut report = Report::default();
        let refused = |path: &str, _: &Marks| {
            vec![Uncarried {
                source: path.to_string(),
                destination: path.to_string(),
                why: crate::marks::carry::NotCarried::Refused(glint_model::marks::NotMarked::Drive),
            }]
        };
        let kept = replace_results(
            &jobs,
            results,
            "test-3",
            &mut |originals| originals.iter().map(|p| (p.clone(), bin.clone())).collect(),
            &mut report,
            &refused,
        );
        assert!(kept.is_empty());
        assert_eq!(report.marks_left.len(), 1, "{:?}", report.marks_left);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_copy_fallback_leaves_no_partial_file() {
        let dir = std::env::temp_dir().join(format!("glint-actions-partial-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let folder = dir.join("out");
        // No made file: the rename fails, and the copy fallback is the one that runs.
        let placed = place_with(&dir.join("made.txt"), &folder, OsStr::new("x.txt"), |_, to| {
            fs::write(to, "half")?;
            Err(io::Error::other("no room"))
        });
        assert!(placed.is_err());
        assert!(
            !folder.join("x.txt").exists(),
            "a copy cut short is not left under the name meant for the whole file"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn places_a_made_file_with_every_unit_of_its_folder_and_name() {
        let dir = std::env::temp_dir().join(format!("glint-actions-surrogate-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (file, folder) = crate::testing::surrogate_names(&dir);
        let first = dir.join(&folder).join("first.txt");
        let small = Output::Beside {
            suffix: " (small)".into(),
        };
        let (to_folder, name) = destination(&first, &dir.join(&file), &small);
        let to = place(&dir.join(&file), &to_folder, &name).unwrap();
        let wanted = crate::testing::name_with("a", 0xD800, "b (small).txt");
        assert_eq!(to, dir.join(&folder).join(wanted));
        assert_eq!(fs::read_to_string(&to).unwrap(), "kept");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn runs_jobs_and_places_what_they_make() {
        let dir = std::env::temp_dir().join(format!("glint-actions-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for name in ["a.txt", "b.txt", "a.out"] {
            fs::write(dir.join(name), name).unwrap();
        }
        let jobs = vec![
            Job::one(dir.join("a.txt")),
            Job::one(dir.join("b.txt")),
            Job::one(dir.join("missing.txt")),
        ];
        let stop = AtomicBool::new(false);
        let report = run(
            &Batch {
                owner: 0,
                tag: "test",
                at_once: 2,
                stop: &stop,
            },
            &jobs,
            &Output::Beside { suffix: String::new() },
            &|_| {},
            |job, part, work| -> io::Result<_> {
                part(0.5);
                let text = fs::read_to_string(&job.inputs[0])?;
                let stem = job.inputs[0].file_stem().unwrap().to_string_lossy();
                let made = work.join(format!("{stem}.out"));
                fs::write(&made, text.to_uppercase())?;
                Ok(vec![made])
            },
        )
        .unwrap();
        // a.out was there already: a (2) beside it; b.out is new; the missing file failed.
        assert_eq!(report.made.len(), 2);
        assert!(report.made[0].ends_with("a (2).out"), "{:?}", report.made);
        assert_eq!(fs::read_to_string(dir.join("a (2).out")).unwrap(), "A.TXT");
        assert_eq!(fs::read_to_string(dir.join("a.out")).unwrap(), "a.out");
        assert_eq!(report.failed.len(), 1);
        assert!(report.failed[0].0.ends_with("missing.txt"));
        // The work folder went.
        assert!(
            !fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(".glint-"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_what_a_failing_tool_said() {
        let stop = AtomicBool::new(false);
        let mut command = Command::new("cmd");
        command.args(["/c", "echo first & echo oops 1>&2 & exit 3"]);
        let mut lines = Vec::new();
        let err = run_tool(command, "cmd", &stop, |l| lines.push(l.to_string()))
            .err()
            .unwrap();
        assert!(
            matches!(&err, ToolError::Said { name, words } if name == "cmd" && words == "oops"),
            "{err}"
        );
        assert_eq!(lines, ["first "]);
        // The tool's two lines are set apart by the catalog's separator, which the pseudo-language brackets.
        let said = glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
            let mut command = Command::new("cmd");
            command.args(["/c", "echo first & echo second & exit 3"]);
            run_tool(command, "cmd", &stop, |_| {}).err().unwrap()
        });
        assert!(
            matches!(&said, ToolError::Said { words, .. } if words == "[first · second ·]"),
            "{said:?}"
        );

        let run = |program: &str, args: &[&str], stop| {
            let mut command = Command::new(program);
            command.args(args);
            run_tool(command, "it", &AtomicBool::new(stop), |_| {}).err().unwrap()
        };
        let silent = run("cmd", &["/c", "exit 3"], false);
        assert_eq!(silent.to_string(), "it stopped with exit code 3");
        let missing = run("glint-no-such-program", &[], false);
        assert!(missing.to_string().starts_with("Couldn't start it: "), "{missing}");
        assert!(matches!(run("cmd", &["/c", "exit"], true), ToolError::Cancelled));
    }

    /// As FFmpeg 9.1 says it when NVIDIA's encoder is given 10 bits, with the progress it was asked to write.
    #[test]
    fn the_reason_ffmpeg_gives_is_said_and_not_what_followed_from_it() {
        let errors = "\
[h264_nvenc @ 0000016719e6e040] No capable devices found
[vost#0:0/h264_nvenc @ 0000016719e79f00] [enc:h264_nvenc @ 0000016719dfa5c0] Error while opening encoder - maybe \
incorrect parameters such as bit_rate, rate, width or height.
[vf#0:0 @ 0000016719e6e400] Error sending frames to consumers: Generic error in an external library
[vf#0:0 @ 0000016719e6e400] Task finished with error: Generic error in an external library
[vost#0:0/h264_nvenc @ 0000016719e79f00] Terminating thread with error: Invalid argument
[out#0/mp4 @ 0000016719e13040] Nothing was written into output file, because at least one of its streams received no \
packets.
";
        let progress = "out_time_us=N/A\ndup_frames=0\ndrop_frames=0\nspeed=0.401x\nprogress=end\n";
        assert_eq!(
            why_it_failed(errors, progress),
            "[h264_nvenc @ 0000016719e6e040] No capable devices found · [out#0/mp4 @ 0000016719e13040] Nothing was \
             written into output file, because at least one of its streams received no packets."
        );
        assert_eq!(why_it_failed("Conversion failed!\r\n", progress), "Conversion failed!");
        assert_eq!(why_it_failed(" \n", "one\ntwo\nthree\n"), "two · three");
        assert_eq!(why_it_failed("", ""), "");
    }

    /// Why an action couldn't start, why a job made nothing and why its tool failed are said in the interface's
    /// language. What the tool printed and Windows' words go in as they were given, inside a sentence of the
    /// catalog's that names the tool.
    #[test]
    fn why_an_action_failed_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            let mut said: Vec<String> = [
                Error::BadSuffix("a:b".into()),
                Error::BadFolder(String::new()),
                Error::NoFiles,
            ]
            .iter()
            .map(Error::to_string)
            .collect();
            said.push(JobError::<ToolError>::Nothing.to_string());
            said.extend(
                [
                    ToolError::Start {
                        name: "FFmpeg".into(),
                        error: io::Error::from_raw_os_error(2),
                    },
                    ToolError::NoOutput("FFmpeg".into()),
                    ToolError::Exit {
                        name: "FFmpeg".into(),
                        code: 3,
                    },
                ]
                .iter()
                .map(ToolError::to_string),
            );
            said
        });
        for text in said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        let printed = ToolError::Said {
            name: "FFmpeg".into(),
            words: "Invalid data found when processing input".into(),
        };
        let said = speaking(Language::Pseudo, || printed.to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert!(
            said.contains("FFmpeg") && said.contains("Invalid data found when processing input"),
            "{said}"
        );
        assert_eq!(
            speaking(Language::En, || printed.to_string()),
            "FFmpeg stopped: Invalid data found when processing input"
        );
        assert_eq!(
            speaking(Language::Pseudo, || ToolError::Cancelled.to_string()),
            "cancelled"
        );
    }
}
