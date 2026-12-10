//! What the import dialog asks of the PC: Windows' pickers, and core's plan and apply.

use crate::dialogs::action_run::{CoreError, Fut, prompted};
use crate::platform::pickers;
use crate::platform::pickers::{Filter, Options};
use crate::{core_bridge, t};
use glint_core::host::ipc::Channel;
use glint_core::marks::{ImportOptions, ImportPlan, ImportReport, Progress};
use glint_win::window::Hwnd;

/// What the dialog asks of the PC. [`CoreBackend`] is the real one; tests give a fake.
pub trait Backend: Send + Sync {
    /// A file the person picks (Windows' open dialog); None when cancelled. `owner` is the window it belongs to.
    fn pick(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError>;
    /// XYplorer's folder, picked the same way.
    fn pick_folder(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError>;
    /// Reads `source` and plans the import (`import_plan`).
    fn plan(&self, source: String, options: ImportOptions) -> Fut<ImportPlan, CoreError>;
    /// Applies the plan, saying how far it is on `progress` (`import_apply`).
    fn apply(&self, plan: ImportPlan, progress: Channel<Progress>) -> Fut<ImportReport, CoreError>;
}

/// glint-core's import, and Windows' pickers.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn pick(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        prompted(pickers::open_file(
            Options::new()
                .title(t!("Import marks").to_string())
                .filter(Filter::new(t!("Marks files").to_string(), &["dat", "jsonl"]))
                .filter(Filter::new(t!("All files").to_string(), &["*"]))
                .owner(owner),
        ))
    }

    fn pick_folder(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        prompted(pickers::open_folder(
            Options::new().title(t!("XYplorer's folder").to_string()).owner(owner),
        ))
    }

    fn plan(&self, source: String, options: ImportOptions) -> Fut<ImportPlan, CoreError> {
        let planning = glint_core::marks::import_plan(source.into(), options);
        core_bridge::call(async move { planning.await.map_err(CoreError::failed) })
    }

    fn apply(&self, plan: ImportPlan, progress: Channel<Progress>) -> Fut<ImportReport, CoreError> {
        let applying = glint_core::marks::import_apply(plan, progress);
        core_bridge::call(async move { applying.await.map_err(CoreError::failed) })
    }
}
