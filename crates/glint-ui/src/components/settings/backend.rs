//! What Settings asks of the PC: glint-core's services and the file pickers.
//!
//! The views never call glint-core themselves. They hold a [`Backend`], so their tests give them a fake with
//! canned answers (the way a dialog takes a `Source`), and nothing in a test touches the real
//! service, the registry or a dialog. [`CoreBackend`] is the real one; every call returns a future that is
//! driven on core's runtime through `core_bridge::run`, so the UI thread never waits.
//!
//! Core hands back some answers as types with private fields (`ToolStatus`, `tools::Progress`, the index's
//! volumes). Those cross here as JSON and become the plain types below.

use crate::components::status_bar::index::IndexError;
use crate::core_bridge::{self, CallError};
use crate::platform::pickers::{self, Filter, Options};
use glint_core::host::{self, Manager as _};
pub use glint_core::proc::Origin;
use glint_core::{openers, verbs};
use std::future::Future;
use std::pin::Pin;

/// A question to the PC, answered later.
pub type Fut<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// A picker's answer as a [`Fut`] (the pickers' futures are `Send` already: they hold only a channel). The pickers
/// still fail with text.
pub(crate) fn from_picker(picked: pickers::Fut<Result<Option<String>, String>>) -> Fut<Option<String>, String> {
    picked
}

/// The task that asked glint-core panicked or was cancelled, so there is no answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct TaskError(String);

impl From<String> for TaskError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

/// Why a tool couldn't be removed.
#[derive(Debug, thiserror::Error)]
pub enum RemoveToolError {
    /// The task that removes it panicked or was cancelled.
    #[error("{0}")]
    Task(String),
    /// The tool isn't there to remove, or its folder can't be deleted.
    #[error(transparent)]
    Tool(#[from] glint_core::tools::Error),
}

impl From<String> for RemoveToolError {
    fn from(message: String) -> Self {
        Self::Task(message)
    }
}

/// How an install or download is going: what it's doing, and bytes when it knows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fetch {
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

/// Where instant search stands (`IndexInfo.state`).
pub use glint_core::index::IndexState;

/// One drive of the index as the service reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Volume {
    /// "C:".
    pub drive: String,
    /// "scanning", "ready" or "error".
    pub state: String,
    pub files: u64,
    pub folders: u64,
    pub memory: u64,
    /// "scan" (the MFT) or "snapshot".
    pub source: String,
    pub build_ms: f64,
    pub progress: u64,
    pub progress_total: u64,
    pub error: Option<String>,
}

/// Instant search's service.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexInfo {
    pub state: IndexState,
    /// The running service's version.
    pub version: Option<String>,
    /// This app's version.
    pub app_version: String,
    pub volumes: Vec<Volume>,
    pub error: Option<String>,
}

impl From<glint_core::index::IndexInfo> for IndexInfo {
    fn from(info: glint_core::index::IndexInfo) -> Self {
        IndexInfo {
            state: info.state,
            version: info.version,
            app_version: info.app_version.to_string(),
            volumes: info
                .volumes
                .into_iter()
                .map(|v| Volume {
                    drive: v.volume,
                    state: v.state,
                    files: v.files,
                    folders: v.folders,
                    memory: v.memory,
                    source: v.source,
                    build_ms: v.build_ms,
                    progress: v.progress,
                    progress_total: v.progress_total,
                    error: v.error,
                })
                .collect(),
            error: info.error,
        }
    }
}

/// One program Glint drives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolInfo {
    pub id: String,
    pub name: String,
    pub used_for: String,
    /// What Install tries first: "release" (winget only when the download can't be had).
    pub source: String,
    /// Where the copy that runs came from; `None` when it's missing.
    pub origin: Option<Origin>,
    pub path: Option<String>,
    pub version: Option<String>,
    /// The version its release download gets.
    pub pinned: Option<String>,
    /// The version Update would bring: only for a copy Glint downloaded that is known to be older.
    pub update: Option<String>,
    /// Glint downloaded this copy, so it can remove it.
    pub removable: bool,
}

impl ToolInfo {
    fn of(tool: &glint_core::tools::ToolStatus) -> ToolInfo {
        ToolInfo {
            id: tool.id.to_string(),
            name: tool.name.to_string(),
            used_for: tool.used_for.to_string(),
            source: tool.source.to_string(),
            origin: tool.origin,
            path: tool.path.clone(),
            version: tool.version.clone(),
            pinned: tool.pinned.map(str::to_string),
            update: tool.update.map(str::to_string),
            removable: tool.removable,
        }
    }
}

/// Everything Settings asks of the PC. See the module notes.
pub trait Backend: Send + Sync + 'static {
    // Instant search (the NTFS index service).
    fn index_status(&self) -> Fut<IndexInfo, IndexError>;
    fn index_enable(&self) -> Fut<IndexInfo, IndexError>;
    /// Updates an older service to this app's build without administrator approval; fails with why not when only the
    /// approval route can, for the caller to offer it. A backend with no service says so.
    fn index_update(&self) -> Fut<IndexInfo, IndexError> {
        Box::pin(async { Err(IndexError::Unavailable) })
    }
    fn index_disable(&self) -> Fut<IndexInfo, CallError>;
    // Tools.
    fn tools_status(&self) -> Fut<Vec<ToolInfo>, TaskError>;
    fn tool_install(&self, id: String, progress: async_channel::Sender<Fetch>) -> Fut<(), CallError>;
    fn tool_remove(&self, id: String) -> Fut<(), RemoveToolError>;
    /// Stops the install of the tool `id`.
    fn cancel_install(&self, id: String);
    // Editors, File Explorer.
    fn openers(&self) -> Fut<Vec<openers::Opener>, TaskError>;
    fn explorer_integration(&self) -> Fut<verbs::Integration, TaskError>;
    fn set_explorer_integration(
        &self,
        menu: bool,
        by_default: bool,
        win_e: Option<bool>,
    ) -> Fut<verbs::Integration, TaskError>;
    fn diagnostics(&self) -> Fut<String, TaskError>;
    // The PC.
    /// A folder the person picks (`None`: cancelled). `owner` is the window's handle.
    fn pick_folder(&self, title: String, start: Option<String>, owner: isize) -> Fut<Option<String>, String>;
    /// A settings file to read.
    fn pick_settings_file(&self, owner: isize) -> Fut<Option<String>, String>;
    /// Where to write a settings file, suggesting `file_name`.
    fn save_settings_file(&self, file_name: String, owner: isize) -> Fut<Option<String>, String>;
}

/// The real thing: glint-core through the app's handle.
pub struct CoreBackend {
    app: host::AppHandle,
}

impl CoreBackend {
    /// The backend over core's handle (from `core_bridge::Core`).
    pub fn new(app: host::AppHandle) -> Self {
        CoreBackend { app }
    }

    /// The main window core's calls take as their owner.
    ///
    /// # Errors
    ///
    /// When the main window isn't open.
    fn window(app: &host::AppHandle) -> Result<host::Window, NoMainWindow> {
        app.window(crate::core_bridge::MAIN).ok_or(NoMainWindow)
    }
}

/// The main window isn't open, so there is no owner for a core call that shows Windows' own prompt.
#[derive(Debug)]
struct NoMainWindow;

impl std::fmt::Display for NoMainWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::t!("Glint's window isn't open"))
    }
}

/// A channel for core that tells `progress` how an install goes.
pub(crate) fn fetch_channel(progress: async_channel::Sender<Fetch>) -> host::ipc::Channel<glint_core::tools::Progress> {
    host::ipc::Channel::new(move |p: glint_core::tools::Progress| {
        let fetch = Fetch {
            stage: p.stage,
            done: p.done,
            total: p.total,
        };
        progress
            .try_send(fetch)
            .map_err(|_| host::Error::from("the window that asked for this has gone"))
    })
}

impl Backend for CoreBackend {
    fn index_status(&self) -> Fut<IndexInfo, IndexError> {
        core_bridge::call(async {
            glint_core::index::index_status()
                .await
                .map(IndexInfo::from)
                .map_err(|e| IndexError::Task(e.to_string()))
        })
    }

    fn index_update(&self) -> Fut<IndexInfo, IndexError> {
        core_bridge::call(async {
            glint_core::index::index_update()
                .await
                .map(IndexInfo::from)
                .map_err(IndexError::from_core)
        })
    }

    fn index_enable(&self) -> Fut<IndexInfo, IndexError> {
        let app = self.app.clone();
        core_bridge::call(async move {
            let window = Self::window(&app).map_err(|NoMainWindow| IndexError::NoWindow)?;
            glint_core::index::index_enable(window)
                .await
                .map(IndexInfo::from)
                .map_err(IndexError::from_core)
        })
    }

    fn index_disable(&self) -> Fut<IndexInfo, CallError> {
        let app = self.app.clone();
        core_bridge::call(async move {
            let window = Self::window(&app).map_err(|e| e.to_string())?;
            glint_core::index::index_disable(window)
                .await
                .map(IndexInfo::from)
                .map_err(CallError::new)
        })
    }

    fn tools_status(&self) -> Fut<Vec<ToolInfo>, TaskError> {
        core_bridge::call(async {
            let tools = glint_core::tools::tools_status()
                .await
                .map_err(|e| TaskError::from(e.to_string()))?;
            Ok(tools.iter().map(ToolInfo::of).collect())
        })
    }

    fn tool_install(&self, id: String, progress: async_channel::Sender<Fetch>) -> Fut<(), CallError> {
        let app = self.app.clone();
        core_bridge::call(async move {
            let installs = app.state::<glint_core::tools::Installs>();
            glint_core::tools::tool_install(id, fetch_channel(progress), installs)
                .await
                .map(drop)
                .map_err(CallError::new)
        })
    }

    fn tool_remove(&self, id: String) -> Fut<(), RemoveToolError> {
        core_bridge::call(async move { glint_core::tools::tool_remove(id).await.map(drop).map_err(Into::into) })
    }

    fn cancel_install(&self, id: String) {
        let installs = self.app.state::<glint_core::tools::Installs>();
        glint_core::tools::tool_cancel_install(&id, &installs);
    }

    fn openers(&self) -> Fut<Vec<openers::Opener>, TaskError> {
        core_bridge::call(async { openers::openers().await.map_err(|e| TaskError::from(e.to_string())) })
    }

    fn explorer_integration(&self) -> Fut<verbs::Integration, TaskError> {
        let reading = verbs::explorer_integration(self.app.clone());
        core_bridge::call(async move { reading.await.map_err(|e| TaskError::from(e.to_string())) })
    }

    fn set_explorer_integration(
        &self,
        menu: bool,
        by_default: bool,
        win_e: Option<bool>,
    ) -> Fut<verbs::Integration, TaskError> {
        let changing = verbs::set_explorer_integration(self.app.clone(), menu, by_default, win_e);
        core_bridge::call(async move { changing.await.map_err(|e| TaskError::from(e.to_string())) })
    }

    fn diagnostics(&self) -> Fut<String, TaskError> {
        let gathering = glint_core::diagnostics(self.app.clone());
        core_bridge::call(async move { gathering.await.map_err(|e| TaskError::from(e.to_string())) })
    }

    fn pick_folder(&self, title: String, start: Option<String>, owner: isize) -> Fut<Option<String>, String> {
        let mut options = Options::new().title(title).owner(owner);
        if let Some(start) = start.filter(|s| !s.trim().is_empty()) {
            options = options.start(start);
        }
        from_picker(pickers::open_folder(options))
    }

    fn pick_settings_file(&self, owner: isize) -> Fut<Option<String>, String> {
        let options = Options::new()
            .title(crate::t!("Import settings"))
            .filter(Filter::new("Glint settings", &["json"]))
            .owner(owner);
        from_picker(pickers::open_file(options))
    }

    fn save_settings_file(&self, file_name: String, owner: isize) -> Fut<Option<String>, String> {
        let options = Options::new()
            .title(crate::t!("Export settings"))
            .filter(Filter::new("Glint settings", &["json"]))
            .owner(owner);
        from_picker(pickers::save_file(options, &file_name))
    }
}

impl IndexInfo {
    /// Whether the service runs an older build than the app's: true after the app updated itself. (A newer
    /// one, from another account's Glint, serves this one as it is.)
    pub fn outdated(&self) -> bool {
        let older = |service: &str| glint_core::index::newer(&self.app_version, service);
        self.state == IndexState::On && self.version.as_deref().is_some_and(older)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_is_outdated_only_when_it_runs_and_is_older() {
        let info = |state, version: Option<&str>, app: &str| IndexInfo {
            state,
            version: version.map(str::to_string),
            app_version: app.to_string(),
            volumes: Vec::new(),
            error: None,
        };
        assert!(info(IndexState::On, Some("0.9.5"), "0.10.0").outdated());
        assert!(!info(IndexState::On, Some("0.10.0"), "0.10.0").outdated());
        assert!(!info(IndexState::On, Some("0.11.0"), "0.10.0").outdated());
        assert!(!info(IndexState::Stopped, Some("0.9.5"), "0.10.0").outdated());
        assert!(!info(IndexState::On, None, "0.10.0").outdated());
        assert!(!info(IndexState::On, Some("0.9.5"), "0.10.0-beta").outdated());
    }

    #[test]
    fn a_tool_is_read_from_what_core_says_of_it() {
        let tool = ToolInfo::of(&glint_core::tools::ToolStatus {
            id: "rg",
            name: "ripgrep",
            used_for: "Text search",
            source: "release",
            origin: Some(Origin::Bundled),
            path: Some("C:\\rg.exe".into()),
            version: Some("14.1.0".into()),
            pinned: Some("14.1.0"),
            update: None,
            removable: false,
        });
        assert_eq!((tool.id.as_str(), tool.origin), ("rg", Some(Origin::Bundled)));
        assert_eq!(
            (tool.used_for.as_str(), tool.pinned.as_deref()),
            ("Text search", Some("14.1.0"))
        );
    }
}
