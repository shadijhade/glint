//! Get access: into a folder Windows keeps this user out of (C:\PerfLogs, another account's profile),
//! as File Explorer's Continue button does it. Their account is given read access to the folder and
//! what's in it, for good (see `shadui_index::access`); Windows asks for administrator approval unless
//! the folder is theirs to change.

use crate::host::Window;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{fsx, said};
use glint_model::english;
use shadui_index::access::{self, Failure};
use std::path::Path;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::core::HRESULT;

/// Why access couldn't be given.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The folder path couldn't be resolved.
    #[error(transparent)]
    Fsx(#[from] fsx::Error),
    /// The helper that grants access failed or was declined.
    #[error("{}", failure_words(.0))]
    Failed(#[from] Failure),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// What `failure` says in the interface's language, as shadui-index has no catalog and words its reasons in English.
/// A cancel and Windows' errors keep their own words.
fn failure_words(failure: &Failure) -> String {
    match failure {
        Failure::NotAFolder => said(english!("Only a folder on this PC can be opened up this way"), &[]),
        Failure::Refused => said(
            english!("Even administrators may not change who can open this folder"),
            &[],
        ),
        Failure::Cancelled => failure.to_string(),
        Failure::Other(error) => error
            .raw_os_error()
            .map(windows_words)
            .filter(|words| !words.is_empty())
            .unwrap_or_else(|| error.to_string()),
    }
}

/// Windows' words for the error `code` an `io::Error` holds, in the language of this PC, without the "(os error 5)"
/// that Rust's text for the error ends with. A negative code is an `HRESULT` already.
fn windows_words(code: i32) -> String {
    let hresult = if code < 0 {
        HRESULT(code)
    } else {
        WIN32_ERROR(code.cast_unsigned()).to_hresult()
    };
    hresult.message()
}

/// What Get access came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The folder opens now.
    Granted,
    /// Even administrators may not change who opens it (System Volume Information, `WindowsApps`).
    Refused,
    /// The account may open it now, yet a rule in its permissions denies it.
    StillDenied,
}

/// Gives this account read access to the folder at `path`, and says what came of it.
///
/// # Errors
///
/// When `path` can't be resolved, the helper that grants access can't be found or started, or the approval is
/// declined ([`Failure::Cancelled`]).
pub async fn grant_access(window: Window, path: String) -> Result<Access, Error> {
    let owner = window.hwnd().ok().map(|h| h.0 as isize);
    spawn_blocking(move || {
        let path = fsx::normalize(&path)?;
        let bundled = || crate::index::bundled().map_err(std::io::Error::other);
        match access::request(bundled, Path::new(&path), owner) {
            Ok(()) => Ok(if fsx::probe(Path::new(&path)).is_ok() {
                Access::Granted
            } else {
                Access::StillDenied
            }),
            Err(Failure::Refused) => Ok(Access::Refused),
            Err(Failure::Cancelled) => Err(Failure::Cancelled.into()),
            // Something inside couldn't be changed: the folder opens, and that item says so when opened.
            Err(_) if fsx::probe(Path::new(&path)).is_ok() => Ok(Access::Granted),
            Err(failure) => Err(failure.into()),
        }
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::i18n::{Language, speaking};

    /// Bug: Get access on a network share said "Only a folder on this PC can be opened up this way" in English, as
    /// shadui-index words it, whatever the interface's language.
    #[test]
    fn glints_own_reasons_are_said_in_the_interfaces_language() {
        let own = speaking(Language::Pseudo, || {
            [Failure::NotAFolder, Failure::Refused].map(|failure| Error::Failed(failure).to_string())
        });
        for text in own {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        // A cancel keeps the word the window says nothing for, and Windows' errors are as Windows gives them.
        let (cancelled, windows) = speaking(Language::Pseudo, || {
            (
                Error::Failed(Failure::Cancelled).to_string(),
                Error::Failed(Failure::Other(std::io::Error::other("Access is denied."))).to_string(),
            )
        });
        assert_eq!(cancelled, crate::cancel::CANCELLED);
        assert_eq!(windows, "Access is denied.");
    }

    /// Bug: a Windows error from the helper was said as Rust words it, "Access is denied. (os error 5)". It is said
    /// in Windows' words alone, as Glint says Windows' errors elsewhere.
    #[test]
    fn a_windows_error_is_said_without_rusts_error_number() {
        let denied = Error::Failed(Failure::Other(std::io::Error::from_raw_os_error(5))).to_string();
        assert!(!denied.is_empty() && !denied.contains("os error"), "{denied}");
        assert_eq!(denied, windows_words(5));
        // An HRESULT is said as Windows words it too: E_ACCESSDENIED.
        let hresult = Error::Failed(Failure::Other(std::io::Error::from_raw_os_error(
            0x8007_0005_u32.cast_signed(),
        )));
        assert_eq!(hresult.to_string(), denied);
    }
}
