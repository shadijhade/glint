//! Applying an import: the progress notice, the run on core's runtime, and what happens when it ends.

use super::NOTICE_FOR;
use super::backend::Backend;
use super::happened::open_what_happened;
use super::words::{Outcome, ended_words, outcome};
use crate::dialogs::action_run::CoreError;
use crate::explorer::tags;
use crate::explorer::{UndoAction, UndoId, UndoWhat};
use crate::kit::prelude::*;
use crate::platform::window_state;
use crate::platform::window_state::ProgressState;
use crate::{core_bridge, explorer, state, t};
use glint_core::marks::apply::apply_labels;
use glint_core::marks::{ImportPlan, ImportReport, Progress};
use glint_model::marks::Label;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// The notice that says how far the import is.
pub(super) struct ImportToast;

/// The notice that says what the import did.
pub(super) struct DoneToast;

/// Whether an import is running in this Glint. Imports run one at a time: two at once would share the progress notice
/// and the taskbar, and the first to end would take both down.
struct Running(bool);

impl Global for Running {}

/// Whether an import is running in this Glint.
pub(super) fn is_running(cx: &App) -> bool {
    cx.try_global::<Running>().is_some_and(|running| running.0)
}

/// What a second import says while one runs.
pub(super) fn one_at_a_time() -> Notification {
    Notification::warning(t!("Another import is running. Import these marks once it ends."))
        .title(t!("Couldn't import the marks"))
}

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
/// notice is pushed again only when the percent changes); [`bring_in`] gives the app what it brought, and
/// [`say_ended`] says what happened.
pub(super) fn run(window: &mut Window, cx: &mut App, backend: &Arc<dyn Backend>, plan: ImportPlan, follow: bool) {
    cx.set_global(Running(true));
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
            finished.set(true);
            // The marks are written whatever became of this window, so what they bring comes with them: only the
            // words need the window.
            let ended = AsyncApp::update(cx, |cx| {
                cx.set_global(Running(false));
                bring_in(cx, &plan, follow, result)
            });
            cx.update(|window, cx| say_ended(window, cx, ended, follow)).ok();
        })
        .detach();
}

/// How an import ended.
enum Ended {
    /// Core couldn't apply it.
    Failed(CoreError),
    /// What it did, and its Undo step when it changed anything.
    Done(ImportReport, Option<UndoId>),
}

/// The import's one Undo step and what it is: its marks taken back through its journal, as Settings' take back does,
/// and the labels as they were when the import changed them (`Sequence([Labels, Import])`, run marks first), else
/// either alone; none when it changed nothing. Without a journal its marks can't be taken back.
pub(super) fn undo_step(report: &ImportReport, before: Vec<Label>, made: Vec<Label>) -> Option<(UndoWhat, UndoAction)> {
    let marks = report
        .journal
        .as_ref()
        .map(|journal| UndoAction::Import(PathBuf::from(journal)));
    let labels = (before != made).then_some(UndoAction::Labels { before, made });
    let what = match &marks {
        Some(_) => UndoWhat::Import(report.touched().count()),
        None => UndoWhat::ImportLabels,
    };
    let action = match (labels, marks) {
        (Some(labels), Some(marks)) => UndoAction::Sequence(vec![labels, marks]),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => return None,
    };
    Some((what, action))
}

/// What an applied import gives the app, whatever became of the window it was started in: the plan's labels in the
/// settings, following XYplorer when asked, the paths it changed, or may have changed in part, told to
/// [`tags::TagsChanged`]'s listeners, and one Undo step (see the module's note).
fn bring_in(cx: &mut App, plan: &ImportPlan, follow: bool, result: Result<ImportReport, CoreError>) -> Ended {
    let report = match result {
        Ok(report) => report,
        Err(error) => return Ended::Failed(error),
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
    let paths: Vec<String> = report.touched().map(str::to_string).collect();
    let hub = tags::hub(cx);
    hub.update(cx, |_, cx| cx.emit(tags::TagsChanged { paths }));
    let step = undo_step(&report, labels_before, state::settings(cx).labels.clone()).and_then(|(what, action)| {
        explorer::try_explorer(cx)
            .map(|explorer| explorer.update(cx, |explorer, cx| explorer.remember_undo(what, action, cx)))
    });
    Ended::Done(report, step)
}

/// The notice that says what an import did ([`ended_words`]): a warning when some items couldn't be marked, and an
/// error when none came in.
fn done_notice(report: &ImportReport, follow: bool) -> Notification {
    let (title, words) = ended_words(report, follow);
    let notice = match outcome(report) {
        Outcome::Done => Notification::success(words),
        Outcome::Partly => Notification::warning(words),
        Outcome::Failed => Notification::error(words),
    };
    match title {
        Some(title) => notice.title(title),
        None => notice,
    }
}

/// What the window says when the import ends: the progress taken down, then why it failed, or what it did with
/// What happened and Undo.
fn say_ended(window: &mut Window, cx: &mut App, ended: Ended, follow: bool) {
    window.remove_notification1::<ImportToast>(0usize, cx);
    window_state::taskbar_progress(window, ProgressState::None, None, None);
    let (report, step) = match ended {
        Ended::Done(report, step) => (report, step),
        Ended::Failed(error) => {
            window.push_notification(
                Notification::error(error.to_string()).title(t!("Couldn't import the marks")),
                cx,
            );
            return;
        }
    };
    let key = step.map_or(0, |step| glint_model::num::usize_from_u64(step.0));
    let items = Arc::new(report.items.clone());
    let nothing_listed = items.is_empty();
    let mut note = done_notice(&report, follow)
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
        handle
            .update(cx, |_, window, cx| window.remove_notification1::<DoneToast>(key, cx))
            .ok();
    })
    .detach();
}
