//! Glint's engine: everything that isn't a window. `host` is its side of the app: the handle the window makes at start,
//! with its events, states, windows and folders.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "test helpers may panic freely"))]
// Windows calls belong in glint-win. Each exception here names its reason in an `expect`.
#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod access;
pub mod actions;
pub mod archive;
pub mod aware;
pub mod batch_rename;
pub mod bench;
pub mod cancel;
pub mod checksums;
pub mod cleanup;
pub mod com;
pub mod compare;
pub mod crash;
pub mod data_lens;
pub mod dialogs;
pub mod doctext;
pub mod file_lego;
pub mod filediff;
pub mod find;
pub mod fsx;
pub mod gallery;
pub mod host;
#[expect(
    unused_qualifications,
    reason = "two paths in the update functions, which change only with the user's word"
)]
pub mod index;
pub mod jq;
pub mod lens;
pub mod links;
pub mod locks;
pub mod marks;
pub mod media;
pub mod media_tools;
pub mod newmenu;
pub mod ocr;
pub mod openers;
pub mod proc;
#[cfg(test)]
mod proptests;
pub mod queue;
pub mod recent;
pub mod recycle;
pub mod remote;
mod report;
pub mod retired;
pub mod scrub;
pub mod sheet;
pub mod shell;
pub mod shellmenu;
pub mod sign;
pub mod sizes;
pub mod startup;
pub mod tags;
#[cfg(test)]
mod testing;
mod text_search;
pub mod textenc;
mod threads;
pub mod thumbs;
pub mod time_machine;
pub mod timeline;
pub mod tools;
pub mod usage;
pub mod verbs;
pub mod versions;
pub mod watch;
pub mod xray;

pub(crate) use fsx::through_temp;
pub use fsx::{replace_contents, write_whole};
pub use report::diagnostics;
pub use text_search::{
    SearchError, SearchEvent, TEXT_SEARCH, TextMatch, TextSaid, TextSearch, cancel_search, doc_search, rg_args,
    run_doc_search, run_ripgrep_batched, stream_search, text_current, text_folder,
};
pub(crate) use threads::spawn_or_note;
pub use threads::{named_thread, spawn_named};

use crate::host::State;
use proc::{Lanes, Slot};
use std::sync::atomic::Ordering;

/// The work in flight: the ripgrep text search, and each tab's file search (fd and the index) and
/// sizing worker (pdu's engine, sizes.rs) measuring folder sizes or a disk-usage map.
#[derive(Default)]
pub struct AppState {
    /// The running ripgrep process of the text search; starting a search stops the previous one.
    pub search: Slot,
    /// The file searches in flight, one lane per tab.
    pub finds: find::Finds,
    /// The folder-size workers, one lane per tab.
    pub sizes: Lanes,
    /// The disk-usage-map workers, one lane per tab.
    pub usage: Lanes,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("search", &self.search)
            .field("sizes", &self.sizes)
            .field("usage", &self.usage)
            .finish_non_exhaustive()
    }
}

/// Stops every sidecar that runs (the text search, and each tab's file search, folder sizes and
/// disk-usage map) and waits until they've ended, so an update's installer can replace rg, fd and Glint.exe
/// (the sizing workers are copies of it).
///
/// # Errors
///
/// When waiting for the tools to end fails; the message says why.
pub async fn stop_tools(state: State<'_, AppState>) -> Result<(), String> {
    TEXT_SEARCH.fetch_add(1, Ordering::SeqCst);
    state.search.kill();
    doctext::cancel();
    state.finds.stop_all();
    state.sizes.close_all();
    state.usage.close_all();
    fsx::blocking(|| {
        proc::wait_stopped();
        Ok(())
    })
    .await
}

/// Whether the setup program installed this copy (it leaves `uninstall.exe` next to the app; the Scoop
/// manifest deletes the one 7-Zip extracts). Only those update themselves: a Scoop or portable copy, or
/// a dev build, is updated by whatever put it there, so the app just links to the new release.
#[must_use]
pub fn installed_by_setup() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").exists())
}

/// The package this copy runs from, by its family name (`Name_PublisherId`), when it's an MSIX
/// package: the Microsoft Store's, which Windows keeps up to date. Windows keeps such a copy's writes
/// to the current user's registry to itself, so File Explorer's entries and the Run key can't be set
/// from it.
#[expect(unsafe_code, reason = "GetCurrentPackageFamilyName has no wrapper in glint-win yet")]
pub fn package_family() -> Option<&'static str> {
    use windows::Win32::{Foundation::ERROR_SUCCESS, Storage::Packaging::Appx::GetCurrentPackageFamilyName};
    // Process-wide because the package is the same for the whole run, and the call needs only one answer.
    static FAMILY: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let mut name = [0u16; 256];
            let mut len = u32::try_from(name.len()).unwrap_or(u32::MAX);
            // APPMODEL_ERROR_NO_PACKAGE when it isn't one.
            // SAFETY: `name` is 256 units long and `len` says so.
            (unsafe { GetCurrentPackageFamilyName(&raw mut len, Some(windows::core::PWSTR(name.as_mut_ptr()))) }
                == ERROR_SUCCESS)
                .then(|| String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)]))
        })
        .as_deref()
}

/// Whether this copy runs from an MSIX package.
#[must_use]
pub fn packaged() -> bool {
    package_family().is_some()
}

/// The package family when this copy is the Microsoft Store's, installed from the Store (it runs from
/// Program Files\WindowsApps): the instant search service it turns on goes once that package does
/// (`shadui_index::store`). A test package installed from its folder (npm run msix -- --try) isn't one,
/// so taking it out leaves the service where it is.
#[must_use]
pub fn store_package() -> Option<&'static str> {
    let family = package_family()?;
    let apps = std::path::Path::new(&std::env::var_os("ProgramFiles")?).join("WindowsApps");
    let exe = std::env::current_exe().ok()?;
    exe.to_string_lossy()
        .to_lowercase()
        .starts_with(&apps.to_string_lossy().to_lowercase())
        .then_some(family)
}

/// Whether the Microsoft Store keeps this copy up to date (see `package_family`): then the app doesn't
/// look for updates itself.
#[must_use]
pub fn store_copy() -> bool {
    packaged()
}

/// Glint started by itself as a helper: reading a JSON, YAML or TOML file for its tree (jq), measuring folder
/// sizes (pdu's engine), the benchmark CLI, the document reader for Documents search, reading a RAR archive
/// (UnRAR), or the installer's tool installs. Its exit code once it has answered;
/// `None` for the app.
pub fn worker() -> Option<i32> {
    jq::worker()
        .or_else(sizes::worker)
        .or_else(bench::cli)
        .or_else(doctext::worker)
        .or_else(archive::rar::worker)
        .or_else(tools::cli)
        .or_else(retired::cli)
}
