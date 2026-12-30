//! What a copy-queue job says about itself, in words: the pure half of the panel.
//!
//! Everything here is a plain function of a [`JobView`], so the wording, the rounding and the taskbar's choice of state
//! are tested without a window. Text goes through `t!`.

use crate::explorer::Subject;
use crate::i18n::{self, Separator};
use crate::kit::label_and_value;
use crate::platform::window_state::ProgressState;
use crate::t;
use glint_core::queue::{FailureKind, JobKind, JobState, JobView};
use glint_model::format::{format_count, format_size, plural};
use glint_model::num::{saturating_u64, usize_from_u64};
use glint_model::paths::{base_name, parent_path};
use gpui_kit::SharedString;
use std::collections::HashSet;

/// `finished(job)`: done, cancelled or failed.
#[must_use]
pub fn finished(job: &JobView) -> bool {
    job.state.finished()
}

/// Whether a job has ended with nothing left to tell of it: all that was asked for went, or the person cancelled it.
pub(super) fn went_well(job: &JobView) -> bool {
    matches!(job.state, JobState::Done | JobState::Cancelled) && job.errors.is_empty()
}

/// `STATES[job.state]`: the state in words.
pub(super) fn state_text(state: JobState) -> SharedString {
    match state {
        JobState::Waiting => t!("Waiting its turn"),
        JobState::Planning => t!("Looking at what's to copy…"),
        JobState::Copying => t!("Copying"),
        JobState::Checking => t!("Checking the copy"),
        JobState::Paused => t!("Paused"),
        JobState::Asking => t!("Asks you"),
        JobState::Done => t!("Done"),
        JobState::Cancelled => t!("Cancelled"),
        JobState::Failed => t!("Failed"),
    }
}

/// A time in whole seconds, one at the least, and in whole minutes. The minutes are rounded before the hours are taken out
/// of them, so that nothing says 60 of the smaller unit.
fn rounded(seconds: f64) -> (u64, u64) {
    let seconds = saturating_u64(seconds.round().max(1.0));
    (seconds, seconds.saturating_add(30) / 60)
}

/// "2 min left", "8 s left"; empty when there is no speed yet or nothing is left (`left`).
pub(super) fn left(job: &JobView) -> String {
    if job.speed <= 0.0 || job.speed.is_nan() || job.bytes_done >= job.bytes {
        return String::new();
    }
    time_left(glint_model::num::nearest_f64(job.bytes - job.bytes_done) / job.speed)
}

/// What is left of a copy's time, in words: "8 s left", "2 min left".
pub(in crate::components) fn time_left(seconds: f64) -> String {
    let (seconds, minutes) = rounded(seconds);
    if seconds < 60 {
        t!("{n} s left", n = seconds).to_string()
    } else if minutes < 60 {
        t!("{n} min left", n = minutes).to_string()
    } else {
        t!("{h} h {m} min left", h = minutes / 60, m = minutes % 60).to_string()
    }
}

/// How long a finished job took: "12 s", "3 min", "3 h 7 min" (`took`); empty before it has started or finished.
pub(super) fn took(job: &JobView) -> String {
    let (Some(started), Some(finished)) = (job.started.filter(|&s| s != 0), job.finished.filter(|&f| f != 0)) else {
        return String::new();
    };
    let (seconds, minutes) = rounded(glint_model::num::nearest_f64(finished - started) / 1000.0);
    if seconds < 60 {
        t!("{n} s", n = seconds).to_string()
    } else if minutes < 60 {
        t!("{n} min", n = minutes).to_string()
    } else {
        t!("{h} h {m} min", h = minutes / 60, m = minutes % 60).to_string()
    }
}

/// How a finished job ended and what it did: "Done: 10 files (12 MB)". What a move renamed into place is counted in
/// items, as none of its files was copied: "Done: 2 items", and "Done: 2 items and 1 file (3 KB)" when a taken name
/// had it copy one more. How it ended alone where none of its files was copied: why is said after it or under it.
fn done_line(job: &JobView, state: &str) -> SharedString {
    let copied = job.copied();
    let files = plural(usize_from_u64(copied), "file");
    let what = if job.renamed == 0 {
        if copied == 0 && (job.files > 0 || job.state == JobState::Failed) {
            return state.to_owned().into();
        }
        files
    } else {
        let items = plural(usize_from_u64(job.renamed), "item");
        if copied == 0 {
            return label_and_value(state, &items);
        }
        i18n::list(&[items, files])
    };
    t!(
        "{state}: {files} ({size})",
        state = state,
        files = what,
        size = format_size(job.bytes_done.saturating_sub(job.uncopied_bytes))
    )
}

/// The status line under a job's title: how far it is, or how it ended.
#[must_use]
pub fn status_line(job: &JobView) -> String {
    let state = state_text(job.state);
    if finished(job) {
        let mut line = done_line(job, &state).to_string();
        let took = took(job);
        if !took.is_empty() {
            line = i18n::join(
                &[line.as_str(), t!("in {took}", took = took).as_ref()],
                Separator::Sentence,
            );
        }
        if job.skipped > 0 {
            // For translators: after how a copy ended, "Done: 3 files (12 MB) in 2 s · 5 skipped". {n} counts the files left as
            // they were because their name was taken.
            let skipped = t!("{n} skipped", n = format_count(usize_from_u64(job.skipped)));
            line = i18n::join(&[line.as_str(), skipped.as_ref()], Separator::Dot);
        }
        // With no file copied there was nothing to check.
        let copied = job.copied();
        if job.verify && copied > 0 {
            // Compared in signed numbers: more errors than files isn't "all checked". A file that went without its
            // marks was checked. Beside items that were renamed, which nothing checked, the files that were are counted.
            let signed = |count: u64| i64::try_from(count).unwrap_or(i64::MAX);
            let (verified, copied) = (signed(job.verified), signed(copied));
            // The files that couldn't be copied aren't among the copied ones.
            let errors = signed(job.failures(FailureKind::NotDone) as u64) - signed(job.failed);
            let all = verified == copied - errors || verified == copied;
            let checked = if all && job.renamed == 0 {
                t!("each one checked")
            } else {
                t!("{n} checked", n = format_count(usize_from_u64(job.verified)))
            };
            line = i18n::join(&[line.as_str(), checked.as_ref()], Separator::Dot);
        }
        return line;
    }
    let mut parts: Vec<String> = vec![state.to_string()];
    // The bar is full by then, and the check of a big file takes as long as its copy.
    if job.state == JobState::Checking && job.checking.1 > 0 {
        let share = glint_model::num::nearest_f64(job.checking.0) / glint_model::num::nearest_f64(job.checking.1);
        parts.push(t!("{n}%", n = saturating_u64((share * 100.0).min(100.0))).to_string());
    }
    if job.files > 0 {
        parts.push(
            t!(
                "{done} of {total}",
                done = format_count(usize_from_u64(job.files_done)),
                total = plural(usize_from_u64(job.files), "file")
            )
            .to_string(),
        );
    }
    if job.bytes > 0 {
        parts.push(
            t!(
                "{done} of {total}",
                done = format_size(job.bytes_done),
                total = format_size(job.bytes)
            )
            .to_string(),
        );
    }
    if job.speed > 0.0 && job.state == JobState::Copying {
        parts.push(t!("{speed}/s", speed = format_size(saturating_u64(job.speed))).to_string());
        // Empty while no time is known yet, which the join leaves out.
        parts.push(left(job));
    }
    i18n::join(&parts, Separator::Dot)
}

/// What the list of a job's failures is called: how many items didn't go, how many went without their marks, or
/// both ("2 items didn't go, 1 item went without marks"), each counted in the language's own forms.
#[must_use]
pub(super) fn failures_label(job: &JobView) -> String {
    let not_done = match job.failures(FailureKind::NotDone) {
        0 => SharedString::default(),
        n => t!("{what} didn't go", what = plural(n, "item")),
    };
    let marks_left = match job.failures(FailureKind::MarksLeft) {
        0 => SharedString::default(),
        n => t!("{what} went without marks", what = plural(n, "item")),
    };
    i18n::join(&[not_done, marks_left], Separator::Comma)
}

/// A job in a few words, as far as it got: "Copying 3 items to “Backup”" while it runs, then "Copied…",
/// "Stopped copying…" or "Couldn't copy…". One item goes by its name, in the quotes of its own sentence.
#[must_use]
pub fn job_title(job: &JobView) -> String {
    let dest = match base_name(&job.dest) {
        "" => job.dest.as_str(),
        name => name,
    };
    let Some(reached) = Reached::of(job.state) else {
        return under_way(job.kind, Subject::of(&job.sources), dest).into();
    };
    let (kind, done) = match reached {
        Reached::Done => job.outcome(),
        Reached::Stopped | Reached::Failed => (job.kind, job.sources.len()),
    };
    if done < job.sources.len() {
        return some_of((kind, done), job.sources.len(), dest).into();
    }
    match (Subject::of(&job.sources), reached, kind) {
        (Subject::One(name), Reached::Done, JobKind::Move) => {
            t!("Moved “{name}” to “{dest}”", name = name, dest = dest)
        }
        (Subject::One(name), Reached::Done, JobKind::Copy) => {
            t!("Copied “{name}” to “{dest}”", name = name, dest = dest)
        }
        (Subject::One(name), Reached::Stopped, JobKind::Move) => {
            t!("Stopped moving “{name}” to “{dest}”", name = name, dest = dest)
        }
        (Subject::One(name), Reached::Stopped, JobKind::Copy) => {
            t!("Stopped copying “{name}” to “{dest}”", name = name, dest = dest)
        }
        (Subject::One(name), Reached::Failed, JobKind::Move) => {
            t!("Couldn't move “{name}” to “{dest}”", name = name, dest = dest)
        }
        (Subject::One(name), Reached::Failed, JobKind::Copy) => {
            t!("Couldn't copy “{name}” to “{dest}”", name = name, dest = dest)
        }
        (Subject::Many(n), reached, kind) => {
            let what = plural(n, "item");
            match (reached, kind) {
                (Reached::Done, JobKind::Move) => t!("Moved {what} to “{dest}”", what = what, dest = dest),
                (Reached::Done, JobKind::Copy) => t!("Copied {what} to “{dest}”", what = what, dest = dest),
                (Reached::Stopped, JobKind::Move) => {
                    t!("Stopped moving {what} to “{dest}”", what = what, dest = dest)
                }
                (Reached::Stopped, JobKind::Copy) => {
                    t!("Stopped copying {what} to “{dest}”", what = what, dest = dest)
                }
                (Reached::Failed, JobKind::Move) => t!("Couldn't move {what} to “{dest}”", what = what, dest = dest),
                (Reached::Failed, JobKind::Copy) => t!("Couldn't copy {what} to “{dest}”", what = what, dest = dest),
            }
        }
    }
    .to_string()
}

/// What a copy or a move that goes on is called: "Copying 3 items to “Backup”".
pub(in crate::components) fn under_way(kind: JobKind, what: Subject, dest: &str) -> SharedString {
    match (what, kind) {
        (Subject::One(name), JobKind::Move) => t!("Moving “{name}” to “{dest}”", name = name, dest = dest),
        (Subject::One(name), JobKind::Copy) => t!("Copying “{name}” to “{dest}”", name = name, dest = dest),
        (Subject::Many(n), JobKind::Move) => {
            t!("Moving {what} to “{dest}”", what = plural(n, "item"), dest = dest)
        }
        (Subject::Many(n), JobKind::Copy) => {
            t!("Copying {what} to “{dest}”", what = plural(n, "item"), dest = dest)
        }
    }
}

/// What is said of a job that copied or moved only some `of` its items: "Copied 17 of 31 items to “Backup”".
#[must_use]
pub fn some_of(did: (JobKind, usize), of: usize, dest: &str) -> SharedString {
    let (kind, done) = did;
    let (some, total) = (format_count(done), format_count(of));
    match (done, kind) {
        // Every name was taken, and the answer was Skip.
        (0, JobKind::Copy) => t!("Nothing was copied to “{dest}”", dest = dest),
        (0, JobKind::Move) => t!("Nothing was moved to “{dest}”", dest = dest),
        // For translators: some of the items didn't go; {total} is two or more. "Copied 17 of 31 items to “Backup”".
        (_, JobKind::Copy) => t!(
            "Copied {done} of {total} items to “{dest}”",
            done = some,
            total = total,
            dest = dest
        ),
        // For translators: some of the items didn't go; {total} is two or more. "Moved 17 of 31 items to “Backup”".
        (_, JobKind::Move) => t!(
            "Moved {done} of {total} items to “{dest}”",
            done = some,
            total = total,
            dest = dest
        ),
    }
}

/// How far a job that has ended got, as its title says it.
#[derive(Clone, Copy)]
enum Reached {
    /// Finished.
    Done,
    /// Cancelled.
    Stopped,
    /// Nothing was copied, there was no room, or the worker panicked.
    Failed,
}

impl Reached {
    /// How far a job in `state` got. `None` while it waits, goes on, is paused or asks.
    fn of(state: JobState) -> Option<Reached> {
        match state {
            JobState::Waiting
            | JobState::Planning
            | JobState::Copying
            | JobState::Checking
            | JobState::Paused
            | JobState::Asking => None,
            JobState::Done => Some(Reached::Done),
            JobState::Cancelled => Some(Reached::Stopped),
            JobState::Failed => Some(Reached::Failed),
        }
    }
}

/// Where a job's items came from, for its tooltip: each folder once, in order.
#[must_use]
pub fn job_from(job: &JobView) -> String {
    let mut seen = HashSet::new();
    let folders: Vec<String> = job
        .sources
        .iter()
        .map(|source| parent_path(source))
        .filter(|folder| seen.insert(folder.clone()))
        .collect();
    i18n::list(&folders)
}

/// How the taskbar button's bar should look for these jobs: no bar with nothing running, yellow when one asks something or
/// all running jobs are paused, green with a value when bytes are known, else a marquee. The numbers are the running jobs'
/// bytes done and total.
#[must_use]
pub fn taskbar(jobs: &[JobView]) -> (ProgressState, u64, u64) {
    let running: Vec<&JobView> = jobs.iter().filter(|j| !finished(j)).collect();
    let total: u64 = running.iter().map(|j| j.bytes).sum();
    let done: u64 = running.iter().map(|j| j.bytes_done).sum();
    let state = if running.is_empty() {
        ProgressState::None
    } else if running.iter().any(|j| j.state == JobState::Asking) || running.iter().all(|j| j.state == JobState::Paused)
    {
        ProgressState::Paused
    } else if total > 0 {
        ProgressState::Normal
    } else {
        ProgressState::Indeterminate
    };
    (state, done, total)
}

/// What changed about the taskbar bar: the same string means the same bar, which keeps it from being set again for
/// every event (it moves in steps of half a percent).
pub(super) fn taskbar_key(state: ProgressState, done: u64, total: u64) -> String {
    let steps = saturating_u64(
        (glint_model::num::nearest_f64(done) / glint_model::num::nearest_f64(total.max(1)) * 200.0).round(),
    );
    format!("{state:?} {steps}")
}
