//! What a copy-queue job says about itself, in words: the pure half of the panel.
//!
//! Everything here is a plain function of a [`JobView`], so the wording, the rounding and the taskbar's choice of state
//! are tested without a window. Text goes through `t!`.

use crate::i18n::{self, Separator};
use crate::platform::window_state::ProgressState;
use crate::t;
use glint_core::queue::{FailureKind, JobKind, JobState, JobView};
use glint_model::format::{format_count, format_size, plural};
use glint_model::num::{saturating_u64, usize_from_u64};
use glint_model::paths::{base_name, parent_path};
use gpui_kit::SharedString;

/// `finished(job)`: done, cancelled or failed.
#[must_use]
pub fn finished(job: &JobView) -> bool {
    job.state.finished()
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

/// "2 min left", "8 s left"; empty when there is no speed yet or nothing is left (`left`).
pub(super) fn left(job: &JobView) -> String {
    if job.speed <= 0.0 || job.speed.is_nan() || job.bytes_done >= job.bytes {
        return String::new();
    }
    let seconds = glint_model::num::nearest_f64(job.bytes - job.bytes_done) / job.speed;
    if seconds < 60.0 {
        t!("{n} s left", n = saturating_u64(seconds.round().max(1.0))).to_string()
    } else if seconds < 3600.0 {
        t!("{n} min left", n = saturating_u64((seconds / 60.0).round())).to_string()
    } else {
        t!(
            "{h} h {m} min left",
            h = saturating_u64((seconds / 3600.0).floor()),
            m = saturating_u64(((seconds % 3600.0) / 60.0).round())
        )
        .to_string()
    }
}

/// How long a finished job took: "12 s", "3 min" (`took`); empty before it has started or finished.
pub(super) fn took(job: &JobView) -> String {
    let (Some(started), Some(finished)) = (job.started.filter(|&s| s != 0), job.finished.filter(|&f| f != 0)) else {
        return String::new();
    };
    let seconds = glint_model::num::nearest_f64(finished - started) / 1000.0;
    if seconds < 60.0 {
        t!("{n} s", n = saturating_u64(seconds.round().max(1.0))).to_string()
    } else {
        t!("{n} min", n = saturating_u64((seconds / 60.0).round())).to_string()
    }
}

/// The status line under a job's title: how far it is, or how it ended.
#[must_use]
pub fn status_line(job: &JobView) -> String {
    let state = state_text(job.state);
    if finished(job) {
        let mut line = t!(
            "{state}: {files} ({size})",
            state = state,
            files = plural(usize_from_u64(job.files_done), "file"),
            size = format_size(job.bytes_done)
        )
        .to_string();
        let took = took(job);
        if !took.is_empty() {
            line = format!("{line} {}", t!("in {took}", took = took));
        }
        if job.verify {
            // Compared in signed numbers: more errors than files isn't "all checked". A file that went without its
            // marks was checked.
            let verified = i64::try_from(job.verified).unwrap_or(i64::MAX);
            let files_done = i64::try_from(job.files_done).unwrap_or(i64::MAX);
            let errors = i64::try_from(job.failures(FailureKind::NotDone)).unwrap_or(i64::MAX);
            let checked = if verified == files_done - errors || verified == files_done {
                t!("each one checked")
            } else {
                t!("{n} checked", n = format_count(usize_from_u64(job.verified)))
            };
            line = format!("{line} · {checked}");
        }
        return line;
    }
    let mut parts: Vec<String> = vec![state.to_string()];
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
        // No " · " is left dangling when no time is known yet.
        let left = left(job);
        if !left.is_empty() {
            parts.push(left);
        }
    }
    parts.join(" · ")
}

/// What the list of a job's failures is called: how many items didn't go, how many went without their marks, or
/// both ("2 didn't go, 1 went without its marks").
#[must_use]
pub(super) fn failures_label(job: &JobView) -> String {
    let not_done = match job.failures(FailureKind::NotDone) {
        0 => SharedString::default(),
        1 => t!("1 didn't go"),
        n => t!("{n} didn't go", n = format_count(n)),
    };
    let marks_left = match job.failures(FailureKind::MarksLeft) {
        0 => SharedString::default(),
        1 => t!("1 went without its marks"),
        n => t!("{n} went without their marks", n = format_count(n)),
    };
    i18n::join(&[not_done, marks_left], Separator::Comma)
}

/// A job in a few words, as far as it got: "Copying 3 items to “Backup”" while it runs, then "Copied…",
/// "Stopped copying…" or "Couldn't copy…".
#[must_use]
pub fn job_title(job: &JobView) -> String {
    let what = match job.sources.as_slice() {
        [only] => format!("“{}”", base_name(only)),
        many => plural(many.len(), "item"),
    };
    let dest = match base_name(&job.dest) {
        "" => job.dest.as_str(),
        name => name,
    };
    let moving = job.kind == JobKind::Move;
    match job.state {
        JobState::Waiting
        | JobState::Planning
        | JobState::Copying
        | JobState::Checking
        | JobState::Paused
        | JobState::Asking => {
            if moving {
                t!("Moving {what} to “{dest}”", what = what, dest = dest)
            } else {
                t!("Copying {what} to “{dest}”", what = what, dest = dest)
            }
        }
        JobState::Done => {
            if moving {
                t!("Moved {what} to “{dest}”", what = what, dest = dest)
            } else {
                t!("Copied {what} to “{dest}”", what = what, dest = dest)
            }
        }
        JobState::Cancelled => {
            if moving {
                t!("Stopped moving {what} to “{dest}”", what = what, dest = dest)
            } else {
                t!("Stopped copying {what} to “{dest}”", what = what, dest = dest)
            }
        }
        JobState::Failed => {
            if moving {
                t!("Couldn't move {what} to “{dest}”", what = what, dest = dest)
            } else {
                t!("Couldn't copy {what} to “{dest}”", what = what, dest = dest)
            }
        }
    }
    .to_string()
}

/// Where a job's items came from, for its tooltip: each folder once, in order.
#[must_use]
pub fn job_from(job: &JobView) -> String {
    let mut seen: Vec<String> = Vec::new();
    for source in &job.sources {
        let parent = parent_path(source);
        if !seen.contains(&parent) {
            seen.push(parent);
        }
    }
    i18n::list(&seen)
}

/// How the taskbar button's bar should look for these jobs: no bar with nothing running, yellow when all running jobs
/// are paused, green with a value when bytes are known, else a marquee. The numbers are the running jobs' bytes done
/// and total.
#[must_use]
pub fn taskbar(jobs: &[JobView]) -> (ProgressState, u64, u64) {
    let running: Vec<&JobView> = jobs.iter().filter(|j| !finished(j)).collect();
    let total: u64 = running.iter().map(|j| j.bytes).sum();
    let done: u64 = running.iter().map(|j| j.bytes_done).sum();
    let state = if running.is_empty() {
        ProgressState::None
    } else if running.iter().all(|j| j.state == JobState::Paused) {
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
