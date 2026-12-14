//! Convert to UTF-8: files rewritten in their place, with Undo.

use crate::components::menus::kinds::on_disk;
use crate::components::preview::on_core::{self, TaskError};
use crate::dialogs::action_run::{self, CoreError, Fut};
use crate::explorer::UndoWhat;
use crate::kit::prelude::*;
use crate::{core_bridge, t};
use glint_core::actions::{Output, Report};
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use gpui_kit::Task;
use std::path::PathBuf;
use std::sync::Arc;

/// A conversion to UTF-8: the files and the encoding to read them as (None: as detected). The app uses core's;
/// tests pass fakes through `init_convert_with`.
pub(super) type Convert = Arc<dyn Fn(Vec<String>, Option<String>) -> Fut<Report, ConvertError> + Send + Sync>;

/// Why a conversion to UTF-8 made nothing.
#[derive(Debug, thiserror::Error)]
pub(super) enum ConvertError {
    /// There is no main window or no core to run it.
    #[error(transparent)]
    Unavailable(#[from] CoreError),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Convert(#[from] glint_core::textenc::Error),
}

struct SharedConvert(Convert);

impl Global for SharedConvert {}

/// Sets the conversion in use (tests pass a fake). [`converter`] gives core's if this was never called.
#[cfg(test)]
pub(super) fn init_convert_with(cx: &mut App, convert: Convert) {
    cx.set_global(SharedConvert(convert));
}

/// The conversion in use: glint-core's `text_to_utf8`, replacing the files, owned by the main window.
fn converter(cx: &App) -> Convert {
    if let Some(shared) = cx.try_global::<SharedConvert>() {
        return shared.0.clone();
    }
    match cx.try_global::<core_bridge::Core>() {
        Some(core) => {
            let app = core.app.clone();
            Arc::new(move |files, encoding| match action_run::main_window(&app) {
                Ok(window) => {
                    // The progress is not shown; the receiver goes, and core ignores a send that fails.
                    let (progress, _) = core_bridge::stream();
                    let converting = glint_core::textenc::text_to_utf8(
                        window,
                        files.into_iter().map(PathBuf::from).collect(),
                        encoding,
                        Output::Replace,
                        progress,
                    );
                    Box::pin(on_core::try_run(converting))
                }
                Err(reason) => Box::pin(async move { Err(ConvertError::Unavailable(reason)) }),
            })
        }
        None => Arc::new(|_, _| Box::pin(async { action_run::no_core().await.map_err(ConvertError::Unavailable) })),
    }
}

/// Whether the encoding menu offers Convert to UTF-8 for `entry`, read as `encoding` (None for plain UTF-8). It does
/// for a file on disk, not in an archive, the Recycle Bin or a closed folder, that isn't UTF-8 already.
#[must_use]
pub(super) fn can_convert_to_utf8(entry: &FileEntry, encoding: Option<&str>) -> bool {
    !entry.dir && on_disk(entry) && encoding.is_some_and(|label| !label.eq_ignore_ascii_case("utf-8"))
}

/// Convert to UTF-8: `paths` rewritten as UTF-8, read as `encoding` (None: as detected), the originals recycled. A
/// conversion offers Undo; one that fails says why. The task ends with whether anything was made.
pub fn convert_to_utf8(paths: Vec<String>, encoding: Option<String>, window: &mut Window, cx: &mut App) -> Task<bool> {
    let call = converter(cx)(paths, encoding);
    window.spawn(cx, async move |cx| {
        let outcome = call.await;
        cx.update(|window, cx| converted(outcome, window, cx)).unwrap_or(false)
    })
}

/// Tells the person how a conversion went; whether it made anything.
fn converted(outcome: Result<Report, ConvertError>, window: &mut Window, cx: &mut App) -> bool {
    let report = match outcome {
        Ok(report) => report,
        Err(error) => {
            window.push_notification(
                Notification::error(error.to_string()).title(t!("Couldn't convert it to UTF-8")),
                cx,
            );
            return false;
        }
    };
    let made = report.made.len();
    if made > 0 {
        let done = t!("Converted {files} to UTF-8", files = plural(made, "file"));
        action_run::offer_undo(&report, UndoWhat::ConvertToUtf8(made), done, window, cx);
    }
    if let Some((_, reason)) = report.failed.first() {
        let title = failure_title(made, report.failed.len());
        window.push_notification(Notification::error(reason.clone()).title(title), cx);
    }
    if let Some((_, reason)) = report.marks_left.first() {
        let files = plural(report.marks_left.len(), "file");
        window.push_notification(
            Notification::error(reason.clone()).title(t!("The marks of {files} didn't come along", files = files)),
            cx,
        );
    }
    made > 0
}

/// The title over why a conversion failed: how many files weren't converted when others were, or that it couldn't
/// be done at all.
pub(super) fn failure_title(made: usize, failed: usize) -> SharedString {
    if made > 0 {
        t!("{files} not converted", files = plural(failed, "file"))
    } else {
        t!("Couldn't convert it to UTF-8")
    }
}
