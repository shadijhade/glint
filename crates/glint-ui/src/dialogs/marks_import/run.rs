//! Applying an import: the progress notice, the run on core's runtime, and what happens when it ends.

use super::NOTICE_FOR;
use super::backend::Backend;
use super::happened::open_what_happened;
use super::words::notice_words_for;
use crate::dialogs::action_run::CoreError;
use crate::dialogs::tags;
use crate::explorer::UndoAction;
use crate::kit::prelude::*;
use crate::platform::window_state;
use crate::platform::window_state::ProgressState;
use crate::{core_bridge, explorer, state, t};
use glint_core::marks::apply::apply_labels;
use glint_core::marks::{ImportPlan, ImportReport, Progress};
use glint_model::format::plural;
use glint_model::marks::Label;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// Settings' labels become `before` when they are still `made` (what an import left them as): one the person
/// changed since is theirs, and stays. Whether they were put back. Undo of an import and Settings' take back both say
/// nothing more than their own words either way.
pub(crate) fn put_labels_back(cx: &mut App, before: &[Label], made: &[Label]) -> bool {
    let same = state::settings(cx).labels == made;
    if same {
        state::update(cx, |settings| settings.labels = before.to_vec());
    }
    same
}

/// The notice that says how far the import is.
pub(super) struct ImportToast;

/// The notice that says what the import did.
pub(super) struct DoneToast;

/// The progress notice, with its percent when there is one.
pub(super) fn working(percent: Option<u8>) -> Notification {
    let words = match percent {
        Some(percent) => t!("Importing marks… {percent}%", percent = percent),
        None => t!("Importing marks…"),
    };
    Notification::info(words).id1::<ImportToast>(0usize).autohide(false)
}

/// How far, in whole percent; None before the total is known.
pub(super) fn percent_of(progress: Progress) -> Option<u8> {
    if progress.total == 0 {
        return None;
    }
    let percent = progress.done.saturating_mul(100) / progress.total;
    Some(u8::try_from(percent.min(100)).unwrap_or(100))
}

/// Runs the import on core's runtime and shows how far it is (progress arrives at most once a frame, and the
/// notice is pushed again only when the percent changes); `finish` says what happened.
pub(super) fn run(window: &mut Window, cx: &mut App, backend: &Arc<dyn Backend>, plan: ImportPlan, follow: bool) {
    let (channel, receiver) = core_bridge::stream::<Progress>();
    let call = backend.apply(plan.clone(), channel);
    window.push_notification(working(None), cx);
    window_state::taskbar_progress(window, ProgressState::Indeterminate, None, None);
    let finished = Rc::new(Cell::new(false));
    let ended = finished.clone();
    window
        .spawn(cx, async move |cx| {
            let mut shown = None;
            while let Ok(mut progress) = receiver.recv().await {
                // Only the newest message each time the task wakes.
                while let Ok(newer) = receiver.try_recv() {
                    progress = newer;
                }
                if ended.get() {
                    break;
                }
                let percent = percent_of(progress);
                let push = shown != percent;
                shown = percent;
                let alive = cx.update(|window, cx| {
                    if progress.total > 0 {
                        window_state::taskbar_progress(
                            window,
                            ProgressState::Normal,
                            Some(progress.done),
                            Some(progress.total),
                        );
                    }
                    if push && !ended.get() {
                        window.push_notification(working(percent), cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    window
        .spawn(cx, async move |cx| {
            let result = call.await;
            let _ = cx.update(|window, cx| {
                finished.set(true);
                finish(window, cx, &plan, follow, result);
            });
        })
        .detach();
}

/// The import's one Undo step and its words: the marks as they were, and the labels as they were when the import
/// changed them (`Sequence([Labels, Marks])`, run marks first), else `Marks` alone; none when nothing changed.
pub(super) fn undo_step(report: &ImportReport, before: Vec<Label>, made: Vec<Label>) -> Option<(String, UndoAction)> {
    let marks = (!report.befores.is_empty()).then(|| UndoAction::Marks(report.befores.clone()));
    let labels = (before != made).then_some(UndoAction::Labels { before, made });
    let action = match (labels, marks) {
        (Some(labels), Some(marks)) => UndoAction::Sequence(vec![labels, marks]),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => return None,
    };
    let what = if report.befores.is_empty() {
        t!("import of labels")
    } else {
        t!("import of {what}", what = plural(report.befores.len(), "item"))
    };
    Some((what.to_string(), action))
}

/// What happens when the import ends (see the module's note for the order).
pub(super) fn finish(
    window: &mut Window,
    cx: &mut App,
    plan: &ImportPlan,
    follow: bool,
    result: Result<ImportReport, CoreError>,
) {
    window.remove_notification1::<ImportToast>(0usize, cx);
    window_state::taskbar_progress(window, ProgressState::None, None, None);
    let report = match result {
        Ok(report) => report,
        Err(error) => {
            window.push_notification(
                Notification::error(error.to_string()).title(t!("Couldn't import the marks")),
                cx,
            );
            return;
        }
    };
    let labels_before = state::settings(cx).labels.clone();
    // A tag.dat that marks nothing yet is only followed: its labels come with the first marks that use them
    // (`marks_follow`), not now, when nothing of XYplorer's is in Glint.
    let only_followed = follow && plan.items.is_empty();
    state::update(cx, |settings| {
        if !only_followed {
            apply_labels(&mut settings.labels, &plan.labels);
        }
        if follow {
            settings.app.follow_xyplorer = true;
        }
    });
    let paths: Vec<String> = report.befores.iter().map(|(path, _)| path.clone()).collect();
    let hub = tags::hub(cx);
    hub.update(cx, |_, cx| cx.emit(tags::TagsChanged { paths }));
    let step = undo_step(&report, labels_before, state::settings(cx).labels.clone()).and_then(|(what, action)| {
        explorer::try_explorer(cx)
            .map(|explorer| explorer.update(cx, |explorer, cx| explorer.remember_undo(what, action, cx)))
    });
    let key = step.map_or(0, |step| glint_model::num::usize_from_u64(step.0));
    let items = Arc::new(report.items.clone());
    let nothing_listed = items.is_empty();
    let mut note = Notification::success(notice_words_for(&report, follow))
        .id1::<DoneToast>(key)
        .autohide(false)
        .content(move |_, _, _| {
            let items = items.clone();
            // With no item there is nothing that happened to list.
            if nothing_listed {
                return div().into_any_element();
            }
            // A row, so the button is as wide as its words and starts where the notice's words do.
            row_start()
                .pt(space(2.))
                .child(
                    Button::new("marks-import-what")
                        .small()
                        .label(t!("What happened"))
                        .on_click(move |_, window, cx| {
                            window.remove_notification1::<DoneToast>(key, cx);
                            open_what_happened(window, cx, items.clone());
                        }),
                )
                .into_any_element()
        });
    if let Some(step) = step {
        note = note.action(move |_, _, _| {
            Button::new("marks-import-undo")
                .label(t!("Undo"))
                .on_click(move |_, window, cx| {
                    window.remove_notification1::<DoneToast>(key, cx);
                    if let Some(explorer) = explorer::try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| explorer.undo(Some(step), cx).detach());
                    }
                })
        });
    }
    window.push_notification(note, cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(NOTICE_FOR).await;
        let _ = handle.update(cx, |_, window, cx| window.remove_notification1::<DoneToast>(key, cx));
    })
    .detach();
}
