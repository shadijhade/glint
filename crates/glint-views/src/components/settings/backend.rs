//! What Settings asks of the PC: glint-core's services and the file pickers.
//!
//! The views never call glint-core themselves. They hold a [`Backend`], so their tests give them a fake with
//! canned answers (the way a dialog takes a `Source`), and nothing in a test touches the real
//! service, the registry or a dialog. [`CoreBackend`] is the real one; every call returns a future that is
//! driven on core's runtime through `core_bridge::call`, so the UI thread never waits.
//!
//! Core hands back some answers as types with private fields (`ToolStatus`, `tools::Progress`, the index's
//! volumes). Those cross here as JSON and become the plain types below.

use crate::components::status_bar::index::IndexError;
use crate::core_bridge::{self, CallError};
use crate::platform::pickers::{self, Filter, Options, PickerError};
use glint_core::host::async_runtime::{JoinError, spawn_blocking};
use glint_core::host::{self, Manager as _};
use glint_core::index::{VolumeSource, VolumeState};
pub(super) use glint_core::proc::Origin;
use glint_core::themes::OfferError;
use glint_core::{everything, openers, verbs};
use glint_model::style::{Listed, ThemeFile};
use glint_win::fonts::{self, Family};
use glint_win::window::Hwnd;
use std::future::Future;
use std::pin::Pin;

/// A question to the PC, answered later.
pub type Fut<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// Why a tool couldn't be removed.
#[derive(Debug, thiserror::Error)]
pub enum RemoveToolError {
    /// The task that removes it panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The tool isn't there to remove, or its folder can't be deleted.
    #[error(transparent)]
    Tool(#[from] glint_core::tools::Error),
}

/// Why the fonts installed couldn't be listed.
#[derive(Debug, thiserror::Error)]
pub enum FontsError {
    /// DirectWrite didn't give them.
    #[error(transparent)]
    Windows(#[from] glint_win::CallError),
    /// The task that reads them panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// How an install or download is going: what it's doing, and bytes when it knows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fetch {
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

/// Where instant search stands (`IndexInfo.state`).
pub(super) use glint_core::index::IndexState;

/// One drive of the index as the service reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Volume {
    /// "C:".
    pub drive: String,
    /// How far its index has come.
    pub state: VolumeState,
    pub files: u64,
    pub folders: u64,
    pub memory: u64,
    /// Where its index came from.
    pub source: VolumeSource,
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
    /// What Glint uses it for, in English: the catalog's key, translated where it is shown.
    pub used_for: &'static str,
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
    /// The tool `id` where it isn't installed, as far as that is known without looking for it.
    pub(super) fn missing(id: &str) -> Option<ToolInfo> {
        let tool = glint_core::tools::get(id)?;
        Some(ToolInfo {
            id: tool.id.to_string(),
            name: tool.name.to_string(),
            used_for: tool.used_for,
            source: "release".to_string(),
            pinned: Some(tool.release.version.to_string()),
            ..ToolInfo::default()
        })
    }

    fn of(tool: &glint_core::tools::ToolStatus) -> ToolInfo {
        ToolInfo {
            id: tool.id.to_string(),
            name: tool.name.to_string(),
            used_for: tool.used_for,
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
    /// How an Everything on this PC does. A backend that knows of none has none.
    fn everything_status(&self) -> Fut<everything::Info, JoinError> {
        Box::pin(async { Ok(everything::Info::default()) })
    }
    // Tools.
    fn tools_status(&self) -> Fut<Vec<ToolInfo>, JoinError>;
    fn tool_install(&self, id: String, progress: async_channel::Sender<Fetch>) -> Fut<(), CallError>;
    fn tool_remove(&self, id: String) -> Fut<(), RemoveToolError>;
    /// Stops the install of the tool `id`.
    fn cancel_install(&self, id: String);
    // Editors, File Explorer.
    fn openers(&self) -> Fut<Vec<openers::Opener>, JoinError>;
    fn explorer_integration(&self) -> Fut<verbs::Integration, JoinError>;
    fn set_explorer_integration(
        &self,
        menu: bool,
        by_default: bool,
        win_e: Option<bool>,
    ) -> Fut<verbs::Integration, verbs::Error>;
    fn diagnostics(&self) -> Fut<String, JoinError>;
    /// The font families installed, with their titles in `language` ("de", "zh-CN"). None for a backend without any.
    fn fonts(&self, language: String) -> Fut<Vec<Family>, FontsError> {
        drop(language);
        Box::pin(async { Ok(Vec::new()) })
    }
    /// The themes the community shares, from the internet. None for a backend without any.
    fn community_themes(&self) -> Fut<Vec<Listed>, glint_core::themes::Error> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// The community's themes as they were the last time they were asked for. None for a backend that keeps none.
    fn kept_themes(&self) -> Fut<glint_core::themes::Kept, glint_core::themes::Error> {
        Box::pin(async { Ok(glint_core::themes::Kept::default()) })
    }
    /// All of the theme that `listed` lists, to look at it: nobody counts that. The one in the list for a backend
    /// without any.
    fn whole_theme(&self, listed: Listed) -> Fut<ThemeFile, glint_core::themes::Error> {
        Box::pin(async move { Ok(listed.theme) })
    }
    /// The theme that `listed` lists, downloaded as the file it is. The one in the list for a backend without any.
    fn community_theme(&self, listed: Listed) -> Fut<ThemeFile, glint_core::themes::Error> {
        Box::pin(async move { Ok(listed.theme) })
    }
    /// Sends the theme whose file says `text` to the community's gallery with this `key`, and gives the number of the
    /// pull request that it is in. A backend without a gallery has no room for any.
    fn offer_theme(&self, text: String, key: String) -> Fut<u64, OfferError> {
        drop((text, key));
        Box::pin(async { Err(OfferError::Full) })
    }
    // The PC.
    /// A folder the person picks (`None`: cancelled). `owner` is the window it belongs to.
    fn pick_folder(
        &self,
        title: String,
        start: Option<String>,
        owner: Option<Hwnd>,
    ) -> Fut<Option<String>, PickerError>;
    /// A settings file to read.
    fn pick_settings_file(&self, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError>;
    /// Where to write a settings file, suggesting `file_name`.
    fn save_settings_file(&self, file_name: String, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError>;
}

/// The real thing: glint-core through the app's handle.
pub struct CoreBackend {
    app: host::AppHandle,
}

impl CoreBackend {
    /// The backend over core's handle (from `core_bridge::Core`).
    #[must_use]
    pub fn new(app: host::AppHandle) -> Self {
        CoreBackend { app }
    }

    /// The main window core's calls take as their owner.
    ///
    /// # Errors
    ///
    /// When the main window isn't open.
    fn window(app: &host::AppHandle) -> Result<host::Window, NoMainWindow> {
        app.window(core_bridge::MAIN).ok_or(NoMainWindow)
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
            stage: p.stage.to_string(),
            done: p.done,
            total: p.total,
        };
        progress.try_send(fetch).map_err(|_| host::Error::Gone)
    })
}

impl Backend for CoreBackend {
    fn index_status(&self) -> Fut<IndexInfo, IndexError> {
        core_bridge::call(async {
            glint_core::index::index_status()
                .await
                .map(IndexInfo::from)
                .map_err(IndexError::from)
        })
    }

    fn index_update(&self) -> Fut<IndexInfo, IndexError> {
        core_bridge::call(async {
            glint_core::index::index_update()
                .await
                .map(IndexInfo::from)
                .map_err(IndexError::from)
        })
    }

    fn index_enable(&self) -> Fut<IndexInfo, IndexError> {
        let app = self.app.clone();
        core_bridge::call(async move {
            let window = Self::window(&app).map_err(|NoMainWindow| IndexError::NoWindow)?;
            glint_core::index::index_enable(window)
                .await
                .map(IndexInfo::from)
                .map_err(IndexError::from)
        })
    }

    fn index_disable(&self) -> Fut<IndexInfo, CallError> {
        let app = self.app.clone();
        core_bridge::call(async move {
            let window = Self::window(&app).map_err(|error| CallError::Failed(error.to_string()))?;
            glint_core::index::index_disable(window)
                .await
                .map(IndexInfo::from)
                .map_err(CallError::new)
        })
    }

    fn everything_status(&self) -> Fut<everything::Info, JoinError> {
        core_bridge::call(everything::status())
    }

    fn tools_status(&self) -> Fut<Vec<ToolInfo>, JoinError> {
        core_bridge::call(async {
            let tools = glint_core::tools::tools_status().await?;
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

    fn openers(&self) -> Fut<Vec<openers::Opener>, JoinError> {
        core_bridge::call(openers::openers())
    }

    fn explorer_integration(&self) -> Fut<verbs::Integration, JoinError> {
        core_bridge::call(verbs::explorer_integration(self.app.clone()))
    }

    fn set_explorer_integration(
        &self,
        menu: bool,
        by_default: bool,
        win_e: Option<bool>,
    ) -> Fut<verbs::Integration, verbs::Error> {
        core_bridge::call(verbs::set_explorer_integration(
            self.app.clone(),
            menu,
            by_default,
            win_e,
        ))
    }

    fn diagnostics(&self) -> Fut<String, JoinError> {
        core_bridge::call(glint_core::diagnostics(self.app.clone()))
    }

    fn fonts(&self, language: String) -> Fut<Vec<Family>, FontsError> {
        core_bridge::call(async move { Ok(spawn_blocking(move || fonts::families(&language)).await??) })
    }

    fn community_themes(&self) -> Fut<Vec<Listed>, glint_core::themes::Error> {
        core_bridge::call(glint_core::themes::community())
    }

    fn kept_themes(&self) -> Fut<glint_core::themes::Kept, glint_core::themes::Error> {
        core_bridge::call(glint_core::themes::kept())
    }

    fn whole_theme(&self, listed: Listed) -> Fut<ThemeFile, glint_core::themes::Error> {
        core_bridge::call(async move { glint_core::themes::whole(&listed).await })
    }

    fn community_theme(&self, listed: Listed) -> Fut<ThemeFile, glint_core::themes::Error> {
        core_bridge::call(async move { glint_core::themes::theme(&listed).await })
    }

    fn offer_theme(&self, text: String, key: String) -> Fut<u64, OfferError> {
        core_bridge::call(glint_core::themes::offer(text, key))
    }

    fn pick_folder(
        &self,
        title: String,
        start: Option<String>,
        owner: Option<Hwnd>,
    ) -> Fut<Option<String>, PickerError> {
        let mut options = Options::new().title(title).owner(owner);
        if let Some(start) = start.filter(|s| !s.trim().is_empty()) {
            options = options.start(start);
        }
        pickers::open_folder(options)
    }

    fn pick_settings_file(&self, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
        let options = Options::new()
            .title(crate::t!("Import settings"))
            .filter(settings_files())
            .owner(owner);
        pickers::open_file(options)
    }

    fn save_settings_file(&self, file_name: String, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
        let options = Options::new()
            .title(crate::t!("Export settings"))
            .filter(settings_files())
            .owner(owner);
        pickers::save_file(options, &file_name)
    }
}

/// The settings files' kind in the Import and Export pickers' list of file types.
fn settings_files() -> Filter {
    // For translators: the kind of file Import settings and Export settings list, files of Glint's settings.
    Filter::new(crate::t!("Glint settings").to_string(), &["json"])
}

impl IndexInfo {
    /// Whether the service runs an older build than the app's: true after the app updated itself. (A newer
    /// one, from another account's Glint, serves this one as it is.)
    #[must_use]
    pub fn outdated(&self) -> bool {
        let older = |service: &str| glint_core::index::newer(&self.app_version, service);
        self.state == IndexState::On && self.version.as_deref().is_some_and(older)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pickers name the settings files' kind in the interface's language, which the pseudo-language marks.
    #[test]
    fn the_pickers_name_the_settings_files_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let english = speaking(Language::En, settings_files);
        assert_eq!(
            (english.name.as_str(), english.extensions),
            ("Glint settings", vec!["json".to_string()])
        );
        let said = speaking(Language::Pseudo, settings_files).name;
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
    }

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

    /// An install's stage reaches Settings → Tools in the interface's language.
    #[test]
    fn an_install_stage_is_shown_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let (progress, heard) = async_channel::unbounded();
        let channel = fetch_channel(progress);
        let unpacking = glint_core::tools::Progress {
            stage: glint_core::tools::Stage::Unpacking,
            done: 0,
            total: 0,
        };
        assert_eq!(speaking(Language::Pseudo, || channel.send(unpacking)), Ok(()));
        let shown = heard.try_recv().expect("the stage came through").stage;
        assert!(shown.starts_with('[') && shown.ends_with(']'), "{shown}");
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
        assert_eq!((tool.used_for, tool.pinned.as_deref()), ("Text search", Some("14.1.0")));
    }
}
