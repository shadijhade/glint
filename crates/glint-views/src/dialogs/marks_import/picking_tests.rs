//! The import's pickers failing: the window says why, and nothing more is read.

use super::backend::Backend;
use super::open_with;
use crate::dialogs::action_run::{CoreError, Fut};
use crate::kit::prelude::*;
use crate::testing::{self, Host};
use glint_core::host::ipc::Channel;
use glint_core::marks::{ImportOptions, ImportPlan, ImportReport, Progress};
use glint_win::window::Hwnd;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use std::sync::{Arc, Mutex};

/// A backend whose pickers fail, and whose plans ask where XYplorer is.
#[derive(Default)]
struct FailingPickers {
    /// The options of every plan asked for.
    planned: Mutex<Vec<ImportOptions>>,
}

impl FailingPickers {
    fn failed() -> Fut<Option<String>, CoreError> {
        Box::pin(async { Err(CoreError::failed("The parameter is incorrect.")) })
    }

    fn planned(&self) -> usize {
        self.planned.lock().map_or(0, |planned| planned.len())
    }
}

impl Backend for FailingPickers {
    fn pick(&self, _: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        Self::failed()
    }

    fn pick_folder(&self, _: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        Self::failed()
    }

    fn plan(&self, source: String, options: ImportOptions) -> Fut<ImportPlan, CoreError> {
        if let Ok(mut planned) = self.planned.lock() {
            planned.push(options.clone());
        }
        let plan = ImportPlan {
            source,
            options,
            needs_base: true,
            ..ImportPlan::default()
        };
        Box::pin(async move { Ok(plan) })
    }

    fn apply(&self, _: ImportPlan, _: Channel<Progress>) -> Fut<ImportReport, CoreError> {
        Box::pin(std::future::pending())
    }
}

/// A window, and the import opened in it on `source` (a picker asks for one when there is none).
fn opened(cx: &mut TestAppContext, backend: &Arc<FailingPickers>, source: Option<&str>) -> VisualTestContext {
    cx.update(testing::init);
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    let backend: Arc<dyn Backend> = backend.clone();
    let source = source.map(str::to_owned);
    visual.update(|window, cx| open_with(window, cx, source, backend));
    visual.run_until_parked();
    visual
}

/// Bug: the error of a file picker that failed was dropped, so Import marks… seemed to do nothing.
#[gpui_kit::test]
fn a_file_picker_that_fails_says_why_and_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let backend = Arc::new(FailingPickers::default());
    let mut visual = opened(cx, &backend, None);
    assert_eq!(testing::notices(&mut visual), 1);
    assert!(!visual.update(WindowExt::has_active_dialog));
    assert_eq!(backend.planned(), 0);
}

/// Bug: the error of the picker for XYplorer's folder was dropped, so Choose its folder… seemed to do nothing.
#[gpui_kit::test]
fn a_folder_picker_that_fails_says_why_and_plans_nothing_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let backend = Arc::new(FailingPickers::default());
    let mut visual = opened(cx, &backend, Some("C:\\x\\tag.dat"));
    assert_eq!(backend.planned(), 1);
    testing::click(&mut visual, "marks-import-base");
    assert_eq!(testing::notices(&mut visual), 1);
    assert_eq!(backend.planned(), 1, "no folder, so no plan with one");
}
