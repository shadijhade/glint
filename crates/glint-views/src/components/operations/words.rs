//! What the window says of an operation, in words: plain functions of an [`Operation`].

use crate::components::copy_queue::{time_left, under_way};
use crate::explorer::Subject;
use crate::i18n::{self, Separator};
use crate::t;
use glint_core::queue::JobKind;
use glint_core::shell::progress::{Doing, Operation, Stage};
use glint_model::format::{format_count, format_size, plural};
use glint_model::num::{nearest_f64, saturating_u64, usize_from_u64};
use glint_model::paths::base_name;
use gpui_kit::SharedString;

/// What an operation is called: "Copying 3 items to “Backup”", "Deleting “old.zip”…".
pub(super) fn title(operation: &Operation) -> SharedString {
    let what = match &operation.name {
        Some(name) if operation.count == 1 => Subject::One(name.clone()),
        _ => Subject::Many(operation.count),
    };
    let dest = operation.dest.as_deref().map(|dest| match base_name(dest) {
        "" => dest,
        name => name,
    });
    let items = plural(operation.count, "item");
    match (operation.doing, dest, what) {
        (Doing::Copying, Some(dest), what) => under_way(JobKind::Copy, what, dest),
        (Doing::Moving, Some(dest), what) => under_way(JobKind::Move, what, dest),
        (Doing::Copying, None, _) => t!("Copying {what}…", what = items),
        (Doing::Moving, None, _) => t!("Moving {what}…", what = items),
        (Doing::Recycling | Doing::Deleting, _, Subject::One(name)) => t!("Deleting “{name}”…", name = name),
        (Doing::Recycling | Doing::Deleting, _, Subject::Many(_)) => t!("Deleting {what}…", what = items),
        (Doing::Restoring, _, Subject::One(name)) => t!("Restoring “{name}”…", name = name),
        (Doing::Restoring, _, Subject::Many(_)) => t!("Restoring {what}…", what = items),
    }
}

/// The line under the title: how far it is, and how long the rest takes.
pub(super) fn status(operation: &Operation) -> String {
    let progress = operation.progress;
    let items = |n: u64| plural(usize_from_u64(n), "item");
    if operation.stage == Stage::Counting {
        let mut parts = vec![t!("Counting the items…").to_string()];
        if progress.items.1 > 0 {
            parts.push(items(progress.items.1));
        }
        if progress.bytes.1 > 0 {
            parts.push(format_size(progress.bytes.1));
        }
        return i18n::join(&parts, Separator::Dot);
    }
    let mut parts = Vec::new();
    match operation.stage {
        Stage::Counting | Stage::Going => {}
        Stage::Paused => parts.push(t!("Paused").to_string()),
        Stage::Asking => parts.push(t!("Waiting for your answer").to_string()),
        Stage::Stopping => parts.push(t!("Stopping…").to_string()),
    }
    let of = |done: String, total: String| t!("{done} of {total}", done = done, total = total).to_string();
    if progress.items.1 > 0 {
        parts.push(of(
            format_count(usize_from_u64(progress.items.0)),
            items(progress.items.1),
        ));
    }
    if progress.bytes.1 > 0 {
        parts.push(of(format_size(progress.bytes.0), format_size(progress.bytes.1)));
    }
    if operation.stage == Stage::Going {
        if operation.speed > 0.0 {
            parts.push(t!("{speed}/s", speed = format_size(saturating_u64(operation.speed))).to_string());
        }
        if let Some(left) = operation.left {
            parts.push(time_left(left.as_secs_f64()));
        }
    }
    i18n::join(&parts, Separator::Dot)
}

/// How much of all the operations is done, in percent. None while one of them is still counted.
pub(super) fn percent(operations: &[Operation]) -> Option<u64> {
    if operations.iter().any(|operation| operation.stage == Stage::Counting) {
        return None;
    }
    Some(saturating_u64((share(points(operations))? * 100.0).round()))
}

/// How much `done` is of `all`, from 0 to 1. None of nothing.
pub(super) fn share((done, all): (u64, u64)) -> Option<f64> {
    (all > 0).then(|| (nearest_f64(done) / nearest_f64(all)).min(1.0))
}

/// The points of all the operations together: those done, and all of them.
pub(super) fn points(operations: &[Operation]) -> (u64, u64) {
    let of = |pick: fn(&Operation) -> u64| operations.iter().map(pick).fold(0, u64::saturating_add);
    (
        of(|operation| operation.progress.points.0),
        of(|operation| operation.progress.points.1),
    )
}

/// What the window is called on the taskbar: the operation, if there is one alone, and how much is done.
pub(super) fn window_title(operations: &[Operation]) -> SharedString {
    let title = match operations {
        [one] => title(one),
        _ => "Glint".into(),
    };
    match percent(operations) {
        Some(percent) => t!("{title}: {n}%", title = title.trim_end_matches('…'), n = percent),
        None => title,
    }
}
