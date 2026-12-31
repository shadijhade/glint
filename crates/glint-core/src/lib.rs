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
mod avif;
pub mod aware;
pub mod batch_rename;
pub mod bench;
pub mod cancel;
pub mod checksums;
pub mod cleanup;
pub mod compare;
pub mod crash;
pub mod data_folder;
pub mod data_lens;
mod device;
pub mod dialogs;
pub mod doctext;
pub mod everything;
pub mod file_dialog;
pub mod file_lego;
pub mod filediff;
pub mod find;
pub mod fsx;
pub mod gallery;
pub mod host;
pub mod index;
pub mod jq;
pub mod lens;
pub mod links;
pub mod locks;
pub mod marks;
pub mod media;
pub mod media_tools;
pub mod metafile;
pub mod newmenu;
pub mod ocr;
pub mod openers;
pub mod operation_window;
mod ordinary;
pub mod plugins;
pub mod portable;
pub mod postscript;
pub mod proc;
pub mod properties;
#[cfg(test)]
mod proptests;
pub mod psd;
pub mod queue;
pub mod quick_access;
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
pub mod text_edit;
mod text_search;
pub mod textenc;
pub mod themes;
mod threads;
pub mod thumbs;
pub mod time_machine;
pub mod timeline;
pub mod told;
pub mod tools;
pub mod usage;
pub mod verbs;
pub mod versions;
pub mod watch;
pub mod win_e;
pub mod xray;

/// Glint's own heap, for the tests that look for a password in memory. The program has it, and not this library.
#[cfg(test)]
#[global_allocator]
static HEAP: glint_win::memory::WipingHeap = glint_win::memory::WipingHeap(std::alloc::System);

pub(crate) use fsx::through_temp;
pub use fsx::{replace_contents, write_whole};
pub use report::diagnostics;
pub use text_search::{SearchError, SearchEvent, TextMatch, TextSaid, TextSearch, cancel_search, run_text_search};
pub(crate) use threads::spawn_or_note;
pub use threads::{named_thread, spawn_named};

use crate::host::State;
use glint_model::paths::into_text;
use proc::{Lanes, Slot};
use std::path::Path;

/// `text` in the interface's language with its `{name}` parts filled from `vars`, for the words a `Display` gives the
/// window. Where `text` is written it is marked `english!` for the translators' list.
pub(crate) fn said(text: &str, vars: &[(&str, &str)]) -> String {
    glint_model::i18n::t(glint_model::i18n::current(), text, vars).into_owned()
}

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
/// When the blocking task that waits for them is cancelled or panics.
pub async fn stop_tools(state: State<'_, AppState>) -> Result<(), host::async_runtime::JoinError> {
    text_search::end_search(&state.search);
    state.finds.stop_all();
    state.sizes.close_all();
    state.usage.close_all();
    host::async_runtime::spawn_blocking(proc::wait_stopped).await
}

/// Whether the setup program installed this copy (it leaves `uninstall.exe` next to the app; the Scoop
/// manifest deletes the one 7-Zip extracts).
#[must_use]
pub fn installed_by_setup() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").exists())
}

/// The package this copy runs from, by its family name (`Name_PublisherId`), when it's an MSIX
/// package: the Microsoft Store's, which Windows keeps up to date. Windows keeps such a copy's writes
/// to the current user's registry to itself, so File Explorer's entries and the Run key can't be set
/// from it.
#[must_use]
pub fn package_family() -> Option<&'static str> {
    // Process-wide because the package is the same for the whole run, and the call needs only one answer.
    static FAMILY: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAMILY
        // Windows allows only ASCII letters, digits, dots and dashes in a package's name, and its publisher id is
        // base 32, so the text is the family name whole.
        .get_or_init(|| glint_win::process::package_family_name().map(into_text))
        .as_deref()
}

/// Whether this copy runs from an MSIX package.
#[must_use]
pub fn packaged() -> bool {
    package_family().is_some()
}

/// The package family when this copy is the Microsoft Store's, installed from the Store (it runs from
/// Program Files\WindowsApps): the instant search service it turns on goes once that package does
/// (`glint_index::store`). A test package installed from its folder (npm run msix -- --try) isn't one,
/// so taking it out leaves the service where it is.
#[must_use]
pub fn store_package() -> Option<&'static str> {
    let family = package_family()?;
    let apps = Path::new(&std::env::var_os("ProgramFiles")?).join("WindowsApps");
    let exe = std::env::current_exe().ok()?;
    is_within(&exe, &apps).then_some(family)
}

/// Whether `path` is `folder` or inside it, part by part and with the case of ASCII letters ignored, as Windows
/// ignores it in the names of these folders.
fn is_within(path: &Path, folder: &Path) -> bool {
    let mut parts = path.components();
    folder.components().all(|part| {
        parts
            .next()
            .is_some_and(|own| own.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
    })
}

/// Whether the Microsoft Store keeps this copy up to date (see `package_family`): then the app doesn't
/// look for updates itself.
#[must_use]
pub fn store_copy() -> bool {
    packaged()
}

/// Glint started by itself as a helper: reading a JSON, YAML or TOML file for its tree (jq), measuring folder
/// sizes (pdu's engine), the benchmark CLI, the document reader for Documents search, reading a RAR archive,
/// drawing metafiles, the installer's tool installs, what the uninstaller asks about the data, being the MCP server of
/// an agent, or giving other programs' windows back once Glint has ended. Its exit code once it has answered; `None` for
/// the app.
pub fn worker() -> Option<i32> {
    jq::worker()
        .or_else(sizes::worker)
        .or_else(bench::cli)
        .or_else(doctext::worker)
        .or_else(archive::rar::worker)
        .or_else(metafile::worker)
        .or_else(tools::cli)
        .or_else(data_folder::cli)
        .or_else(plugins::worker)
        .or_else(operation_window::worker)
        .or_else(retired::cli)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::name_with;
    use std::path::PathBuf;

    #[test]
    fn a_path_is_within_a_folder_part_by_part_whatever_the_case_of_its_letters() {
        let apps = Path::new(r"C:\Program Files\WindowsApps");
        let exe = Path::new(r"c:\program files\windowsapps\Glint_1.0.0.0_x64__abc\Glint.exe");
        assert!(is_within(exe, apps));
        assert!(is_within(apps, apps));
        assert!(!is_within(
            Path::new(r"C:\Program Files\WindowsAppsOld\Glint.exe"),
            apps
        ));
        assert!(!is_within(Path::new(r"C:\Program Files"), apps));
        assert!(!is_within(Path::new(r"D:\Glint\Glint.exe"), apps));
    }

    #[test]
    fn folders_whose_names_differ_in_an_unpaired_surrogate_are_two() {
        let folder = PathBuf::from(name_with(r"C:\Apps\x", 0xD800, "y"));
        let other = PathBuf::from(name_with(r"C:\Apps\x", 0xDC00, "y"));
        assert!(is_within(&folder.join("Glint.exe"), &folder));
        // As text, each holds U+FFFD in place of its surrogate, and one would seem to be inside the other.
        assert!(!is_within(&other.join("Glint.exe"), &folder));
    }
}
