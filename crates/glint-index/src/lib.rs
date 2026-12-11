//! Instant name search, folder sizes and disk-usage maps for whole NTFS drives, as Everything and WizTree do.
//! An elevated service reads each volume's Master File Table once, keeps every name, size, date and attribute in
//! memory, follows the USN change journal to stay current, and answers the app over a named pipe. Only the users
//! who turned the service on, and administrators, can open the pipe.
//!
//! The pure parts (record parsing, the index, queries, snapshots and the wire format) build and test on any OS.
//! Reading volumes, the service and the pipe are Windows-only. Modules that parse data from a drive or a saved
//! index deny `clippy::indexing_slicing` and read with `get` and the helpers in `le`. Unsafe code is limited to
//! `win` and its modules, and to the update code and the pipe, which still call Windows themselves. Every module
//! that holds no update code forbids it.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]
#![warn(missing_docs)]

mod filetime;
/// The entry points the fuzz targets in `fuzz/` run (docs/fuzzing.md).
#[cfg(any(test, fuzzing))]
pub mod fuzzing;
pub mod growth;
pub mod history;
mod le;
mod num;
pub mod proto;
pub mod query;
pub mod record;
pub mod shadow;
pub mod snapshot;
pub mod store;
pub mod tree;
pub mod update;
pub mod usn;
pub mod wtf8;

#[cfg(windows)]
pub mod access;
#[cfg(windows)]
pub mod cli;
#[cfg(windows)]
pub mod client;
#[cfg(windows)]
mod engine;
#[cfg(windows)]
pub mod far;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod pipe;
#[cfg(windows)]
mod refs;
#[cfg(windows)]
mod service;
#[cfg(windows)]
mod volume;
#[cfg(windows)]
mod win;

/// The Windows version as a bug report names it, for example "Windows 11 Home 25H2 (build 26300)".
#[must_use]
#[cfg(windows)]
pub fn windows_version() -> String {
    win::windows_version()
}

/// The service's log, in LocalSystem's profile (administrators can open it).
#[must_use]
#[cfg(windows)]
pub fn log_path() -> Option<std::path::PathBuf> {
    win::data_dir().ok().map(|dir| dir.join("service.log"))
}

/// Removes a file or folder that a test made, with everything in it, if it is there. A test calls this before it
/// starts, for what an earlier run left, and when it ends. What can't be removed, as when something still has it
/// open, stays in the temp folder and changes no test's result.
#[cfg(test)]
pub(crate) fn remove_test_files(path: &std::path::Path) {
    let _ = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
}

/// The Windows service's name (as `sc query` shows it). It keeps the name it was first installed under, the one
/// older apps and uninstallers find the service by.
pub const SERVICE_NAME: &str = "ShadUIRipgrepIndex";
/// What Services and Task Manager call it.
pub const SERVICE_DISPLAY_NAME: &str = "Glint instant search";
/// The executable, bundled next to the app and copied to Program Files when installed. It keeps the name it shipped
/// with: an installed service takes an update only to a file of this name ([`update`]).
pub const SERVICE_EXE: &str = "shadui-index.exe";
/// The pipe the service answers on. It is under the prefix where only administrators and SYSTEM can create a
/// pipe, so nothing else can take the name first. The version changes with incompatible protocol changes.
pub const PIPE_NAME: &str = r"\\.\pipe\ProtectedPrefix\Administrators\shadui-ripgrep-index-v1";
/// Where services before 0.6 answer (and this one, on a Windows without the protected prefix): the
/// app still reaches a service there, to offer its update.
pub const LEGACY_PIPE_NAME: &str = r"\\.\pipe\shadui-ripgrep-index-v1";
/// Reported in the status, so the app can offer to update an older service.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What every Glint error that means the work was stopped, or Windows' approval prompt declined, says. It is defined
/// here, the lowest crate with such an error, and glint-core re-exports it for the crates above. Callers tell a stop
/// by the error's kind, and those from before the kinds matched this word, so it stays in English.
pub const CANCELLED: &str = "cancelled";
