//! Installing, updating and removing tools. A tool's own release is tried first, and winget only when the
//! release can't be downloaded.

use super::download::download;
use super::status::{ToolStatus, status};
use super::winget::{winget, winget_install};
use super::{ENGINE, Error, Tool, folder_of, get};
use crate::host::State;
use crate::host::async_runtime::spawn_blocking;
use crate::host::ipc::Channel;
use crate::plugins;
use crate::proc::{self, Lanes, Origin};
use crate::said;
use glint_model::english;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// How an install is going, for its progress bar: what it's doing, and bytes when it's downloading.
#[derive(Clone, Debug)]
pub struct Progress {
    /// What the install is doing.
    pub stage: Stage,
    /// Bytes downloaded so far. 0 when nothing is downloading.
    pub done: u64,
    /// Bytes the download will take. 0 when it isn't known or nothing is downloading.
    pub total: u64,
}

/// What an install is doing. The window says it in the interface's language ([`Display`](fmt::Display)), and
/// `tools install` in English ([`Stage::english`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Downloading the tool's own release.
    Downloading,
    /// Unpacking the release into the tool's folder.
    Unpacking,
    /// The release couldn't be had, and winget is tried next.
    TryingWinget,
    /// winget is downloading the tool.
    DownloadingWithWinget,
    /// winget is installing the tool.
    InstallingWithWinget,
}

impl Stage {
    /// The stage in English, for `tools install`, whose lines the installer reads in the PC's ANSI code page.
    #[must_use]
    pub fn english(self) -> &'static str {
        match self {
            Self::Downloading => english!("Downloading"),
            Self::Unpacking => english!("Unpacking"),
            Self::TryingWinget => english!("The download didn't work, so Glint tries winget"),
            Self::DownloadingWithWinget => english!("Downloading with winget"),
            Self::InstallingWithWinget => english!("Installing with winget"),
        }
    }
}

impl fmt::Display for Stage {
    /// The stage in the interface's language, for the progress bar.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&said(self.english(), &[]))
    }
}

/// Installs running now: winget's process per tool, or a download's stop flag.
#[derive(Debug, Default)]
pub struct Installs {
    winget: Lanes,
    downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl Installs {
    /// A download starting: its stop flag, which `tool_cancel_install` sets for `id`.
    pub(crate) fn begin(&self, id: &str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        self.downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_string(), stop.clone());
        stop
    }

    pub(crate) fn end(&self, id: &str) {
        self.downloads.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    }

    /// Stops `id`'s install: winget's process, or the download.
    pub(super) fn cancel(&self, id: &str) {
        self.winget.close(id);
        if let Some(stop) = self.downloads.lock().unwrap_or_else(PoisonError::into_inner).get(id) {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

/// Installs or updates a tool (or puts a bundled one back): from the tool's own release, else, when that can't be
/// had, with winget (not in a portable copy).
///
/// # Errors
///
/// Any error from `install`.
pub async fn tool_install(
    id: String,
    on_progress: Channel<Progress>,
    installs: State<'_, Installs>,
) -> Result<ToolStatus, Error> {
    install(&id, on_progress, &installs).await
}

/// Installs or updates the tool `id`, from its release or else with winget.
///
/// # Errors
///
/// When the id is unknown, every way of installing fails ([`Error::AllFailed`]), or the install is cancelled.
pub(crate) async fn install(
    id: &str,
    on_progress: Channel<Progress>,
    installs: &Installs,
) -> Result<ToolStatus, Error> {
    let tool = get(id).ok_or_else(|| Error::Unknown(id.into()))?;
    // The ways to get it, in order (None is its release). The release first: the version Glint is tested with,
    // checked against its SHA-256, for this account alone (no administrator prompt, no winget source to refresh),
    // and Glint knows what it put there. winget went first until 0.12 and made most of the trouble people wrote
    // about: slow, now and then a prompt, a newer version than Glint knows, and a copy on PATH that the one Glint
    // downloaded earlier stood in front of, so Update never ended. winget is tried only when the release can't be
    // had (a network that blocks GitHub), and never over a copy Glint downloaded, which would still stand in front.
    // Never by a portable copy: it would install the tool on the PC, where nobody looks for it once the copy has gone.
    let downloaded = spawn_blocking(move || matches!(tool.located(), Some((_, Origin::Downloaded)))).await?;
    let mut ways: Vec<Option<PathBuf>> = vec![None];
    if !tool.bundled && !downloaded && !tool.winget.is_empty() && !crate::portable::is_portable() {
        ways.extend(winget().map(Some));
    }
    let mut failed = Vec::new();
    for (i, way) in ways.into_iter().enumerate() {
        if i > 0 {
            let _ = on_progress.send(Progress {
                stage: Stage::TryingWinget,
                done: 0,
                total: 0,
            });
        }
        let tried = match way {
            Some(winget) => with_winget(tool, winget, on_progress.clone(), installs).await,
            None => from_release(tool, &on_progress, installs).await,
        };
        match tried {
            Ok(found) => return Ok(found),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => failed.push(e),
        }
    }
    Err(Error::AllFailed(failed))
}

/// Installs a tool with winget; its status, once Glint finds it.
///
/// # Errors
///
/// When winget can't install it or Glint can't find the tool afterwards.
async fn with_winget(
    tool: &'static Tool,
    winget: PathBuf,
    progress: Channel<Progress>,
    installs: &Installs,
) -> Result<ToolStatus, Error> {
    let lane = installs.winget.clone();
    spawn_blocking(move || winget_install(&winget, tool.winget, &lane, tool.id, &progress)).await??;
    found(tool).await
}

/// Downloads a tool's release; its status, once Glint finds it.
///
/// # Errors
///
/// When the release can't be downloaded or the tool isn't found afterwards.
async fn from_release(
    tool: &'static Tool,
    progress: &Channel<Progress>,
    installs: &Installs,
) -> Result<ToolStatus, Error> {
    let stop = installs.begin(tool.id);
    let done = download(tool, &stop, progress).await;
    installs.end(tool.id);
    done?;
    found(tool).await
}

/// A tool's status once it's installed, or an error when Glint can't find it yet.
///
/// # Errors
///
/// When Glint can't find the tool ([`Error::NotFound`]).
async fn found(tool: &'static Tool) -> Result<ToolStatus, Error> {
    proc::forget_locations();
    let found = spawn_blocking(move || status(tool)).await?;
    if found.origin.is_none() {
        return Err(Error::NotFound(tool.name));
    }
    Ok(found)
}

/// Stops the install with this `id`, if one is running.
pub fn tool_cancel_install(id: &str, installs: &State<Installs>) {
    installs.cancel(id);
}

/// Removes a copy Glint downloaded. One installed with winget may be the person's own, used outside
/// Glint too, so it's theirs to uninstall.
///
/// # Errors
///
/// When no tool has the id, it wasn't downloaded by Glint, or its folder can't be removed.
pub async fn tool_remove(id: String) -> Result<ToolStatus, Error> {
    let tool = get(&id).ok_or(Error::Unknown(id))?;
    spawn_blocking(move || {
        if !matches!(tool.located(), Some((_, Origin::Downloaded))) {
            return Err(Error::NotDownloaded(tool.name));
        }
        if tool.id == ENGINE.id {
            // A plugin's process stays for a while after the last thing it did.
            plugins::end_idle();
        }
        let folder = folder_of(tool.id).ok_or(Error::NoDataFolder)?;
        fs::remove_dir_all(&folder).map_err(|error| Error::NotRemoved { name: tool.name, error })?;
        proc::forget_locations();
        Ok(status(tool))
    })
    .await?
}
