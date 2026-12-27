//! Remote connections: Windows shares (`\\nas\photos`) and servers (`\\nas`, which lists its shares), signed in to with
//! Windows' own SMB client (smb.rs). The app sends its connections, without their passwords, at start and whenever they
//! change ([`remote_configure`]); Windows Credential Manager keeps the passwords (`"<app>/remote/<id>"`). A portable
//! copy's stay there only until the user signs out of Windows, as the PC may be somebody else's, unless they are to be
//! kept on this one ([`keep_passwords`]).

pub mod smb;

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::portable::{choose, is_portable, known_choices};
use crate::shell::WindowsError;
use std::io;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use windows::Win32::Foundation::ERROR_NOT_FOUND;

/// A connection to a Windows share, or to a whole server, as the app's settings have it (no password).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connection {
    /// The connection's identifier. Names its secret in Credential Manager.
    pub id: String,
    /// The share's or the server's address, as typed (`\\nas\photos`, `smb://nas/photos`, `\\nas`).
    pub endpoint: String,
    /// The user name to sign in with: "" for this account, or what Windows keeps for the server.
    pub user: String,
}

/// The connections the app has. Process-wide, as every tab and every remote call reads the same ones.
static CONNECTIONS: LazyLock<Mutex<Vec<Connection>>> = LazyLock::new(Default::default);

fn connections() -> MutexGuard<'static, Vec<Connection>> {
    CONNECTIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The connections the app has (it sends them at start and whenever they change).
pub fn remote_configure(now: Vec<Connection>) {
    let gone = {
        let mut kept = connections();
        let gone = smb::changed(&kept, &now);
        *kept = now;
        gone
    };
    // A place whose connection went or now names another one or another user is signed out of (outside the lock: Windows
    // may take a moment), so its next use signs in as it says now.
    smb::forget(&gone);
}

/// The connection with this id, for a change of its password.
fn with_id(id: &str) -> Vec<Connection> {
    connections()
        .iter()
        .filter(|c| c.id.eq_ignore_ascii_case(id))
        .cloned()
        .collect()
}

/// Keeps a connection's password in Credential Manager.
///
/// # Errors
///
/// When Credential Manager can't keep the password.
pub fn remote_secret_set(id: &str, secret: &str) -> Result<(), WindowsError> {
    secrets::write(id, secret)?;
    // It signs in again with the new password.
    smb::forget(&with_id(id));
    Ok(())
}

/// Forgets a connection's password: takes it out of Credential Manager. A connection that kept none is fine.
///
/// # Errors
///
/// When Credential Manager has the password and can't delete it.
pub fn remote_secret_delete(id: &str) -> Result<(), WindowsError> {
    let deleted = nothing_kept_is_fine(secrets::delete(id));
    smb::forget(&with_id(id));
    deleted
}

/// A delete that found nothing to delete did what was asked of it.
///
/// # Errors
///
/// Any other error `deleted` holds.
fn nothing_kept_is_fine(deleted: Result<(), WindowsError>) -> Result<(), WindowsError> {
    match deleted {
        Err(e) if is_not_found(&e) => Ok(()),
        other => other,
    }
}

/// Whether Credential Manager forgets this Glint's passwords once the user signs out of Windows: a portable copy's,
/// unless they are to be kept on this PC.
#[must_use]
pub fn forgets_passwords() -> bool {
    is_portable() && !known_choices().keep_passwords
}

/// Has a portable copy's passwords, those of its connections and of its plugins, stay on this PC once the user has
/// signed out of Windows, or not. It counts for those that Credential Manager has now as well.
///
/// # Errors
///
/// When this copy isn't portable, the choice can't be written down, or Credential Manager can't change how long it
/// keeps one of them.
pub async fn keep_passwords(keep: bool) -> Result<(), KeepError> {
    spawn_blocking(move || keep_all(keep)).await?
}

/// [`keep_passwords`] on this thread.
///
/// # Errors
///
/// As that one, but for the task.
fn keep_all(keep: bool) -> Result<(), KeepError> {
    choose(|choices| choices.keep_passwords = keep).map_err(KeepError::Unwritten)?;
    secrets::keep_all().map_err(KeepError::Unchanged)
}

/// Why passwords aren't kept for as long as was asked.
#[derive(Debug, thiserror::Error)]
pub enum KeepError {
    /// The choice couldn't be written down.
    #[error(transparent)]
    Unwritten(io::Error),
    /// Credential Manager couldn't change one.
    #[error(transparent)]
    Unchanged(WindowsError),
    /// The task failed.
    #[error(transparent)]
    Failed(#[from] JoinError),
}

/// Whether Credential Manager's error says it keeps no such entry.
fn is_not_found(error: &WindowsError) -> bool {
    error.code == ERROR_NOT_FOUND.to_hresult()
}

/// Why the secret kept for a connection couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    /// Credential Manager couldn't give it, with Windows' reason.
    #[error(transparent)]
    Unreadable(WindowsError),
    /// What Credential Manager keeps for it isn't text. A refusal says so in a sentence of its own, so this phrase
    /// stays English.
    #[error("it isn't text")]
    NotText,
}

/// Whether a connection has a secret kept.
///
/// # Errors
///
/// When Credential Manager can't say (see [`SecretError`]).
pub fn remote_secret_saved(id: &str) -> Result<bool, SecretError> {
    secrets::read(id).map(|kept| kept.is_some())
}

/// Tries a connection as it's typed (with `secret`, or the one kept when there's none): counts what's at its top, or
/// what the server shares, or says why it didn't connect. Windows' sign-in waits on the network: off the async threads.
///
/// # Errors
///
/// When the connection names no server, the kept secret can't be read, Windows refuses the sign-in or can't read what's
/// there (see `smb::test`), or the task fails.
pub async fn remote_test(connection: Connection, secret: Option<String>) -> Result<smb::Connected, smb::TestError> {
    let secret = match secret {
        Some(typed) => typed,
        None => smb::kept_password(&connection)?,
    };
    spawn_blocking(move || smb::test(&connection, &secret)).await?
}

/// The app's name, for its secrets' names in Credential Manager (a test copy's stay apart).
/// Set once at start ([`init`]).
static APP: OnceLock<String> = OnceLock::new();

/// Sets the app's name once at start. A second call changes nothing.
pub fn init(app: &str) {
    let _ = APP.set(app.to_string());
}

/// Connections' secrets, in Windows Credential Manager as generic credentials `"<app>/remote/<id>"`, or
/// `"<app> portable-<digest>/remote/<id>"` for a portable copy: its connections are its own, also where another Glint has
/// one of the same id.
pub(crate) mod secrets {
    use super::{SecretError, WindowsError, is_not_found};
    use crate::portable::{self, choices};
    use glint_win::security::credentials::{self, Lasting};

    /// A connection's credential's name.
    pub(crate) fn target(id: &str) -> String {
        name_of(&format!("remote/{id}"))
    }

    /// What this Glint calls the credential for `what`, so that no other's is the same.
    pub(crate) fn name_of(what: &str) -> String {
        let app = super::APP.get().map_or("Glint", String::as_str);
        match portable::name() {
            Some(copy) => format!("{app} {copy}/{what}"),
            None => format!("{app}/{what}"),
        }
    }

    /// Keeps the secret of connection `id` in Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager can't keep the secret.
    pub(crate) fn write(id: &str, secret: &str) -> Result<(), WindowsError> {
        write_target(&target(id), secret)
    }

    /// The secret of connection `id`; None when Credential Manager keeps none.
    ///
    /// # Errors
    ///
    /// When Credential Manager has one but can't give it, or it isn't text.
    pub(crate) fn read(id: &str) -> Result<Option<String>, SecretError> {
        read_target(&target(id))
    }

    /// Deletes the secret of connection `id` from Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager can't delete the entry (it has none for `id`, say).
    pub(crate) fn delete(id: &str) -> Result<(), WindowsError> {
        delete_target(&target(id))
    }

    /// Keeps `secret` in Credential Manager under `target`.
    ///
    /// # Errors
    ///
    /// When `secret` is too long for a credential, or Credential Manager can't keep it.
    pub(crate) fn write_target(target: &str, secret: &str) -> Result<(), WindowsError> {
        let user = target.rsplit('/').next().unwrap_or(target);
        credentials::write(target, user, secret.as_bytes(), lasting()).map_err(WindowsError::from)
    }

    /// How long this Glint has them kept.
    fn lasting() -> Lasting {
        if portable::is_portable() && !choices().keep_passwords {
            Lasting::UntilSignOut
        } else {
            Lasting::UntilDeleted
        }
    }

    /// Has Credential Manager keep all of this Glint's for as long as it now has them kept.
    ///
    /// # Errors
    ///
    /// When Credential Manager can't change one of them.
    pub(super) fn keep_all() -> Result<(), WindowsError> {
        credentials::keep_all(&name_of(""), lasting()).map_err(WindowsError::from)
    }

    /// Deletes all of this Glint's from Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager can't delete one of them. The others are deleted.
    pub(crate) fn delete_all() -> Result<(), WindowsError> {
        credentials::delete_all(&name_of("")).map_err(WindowsError::from)
    }

    /// The secret Credential Manager keeps under `target`; None when it keeps none.
    ///
    /// # Errors
    ///
    /// As [`read`].
    pub(crate) fn read_target(target: &str) -> Result<Option<String>, SecretError> {
        kept(credentials::read(target).map_err(WindowsError::from))
    }

    /// What Credential Manager's answer to a read holds. Only "not found" means no secret, so a share is never signed
    /// in to with an empty password in place of a kept one that couldn't be read.
    ///
    /// # Errors
    ///
    /// As [`read`].
    pub(super) fn kept(read: Result<Vec<u8>, WindowsError>) -> Result<Option<String>, SecretError> {
        match read {
            Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| SecretError::NotText),
            Err(e) if is_not_found(&e) => Ok(None),
            Err(e) => Err(SecretError::Unreadable(e)),
        }
    }

    /// Deletes the entry `target` from Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager has no entry for `target`, or can't delete it.
    pub(crate) fn delete_target(target: &str) -> Result<(), WindowsError> {
        credentials::delete(target).map_err(WindowsError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_ACCESSDENIED;

    #[test]
    fn forgetting_a_password_that_was_never_kept_is_not_a_failure() {
        let said = |code| {
            nothing_kept_is_fine(Err(WindowsError {
                code,
                message: String::new(),
            }))
        };
        assert!(said(ERROR_NOT_FOUND.to_hresult()).is_ok());
        assert!(said(E_ACCESSDENIED).is_err());
        assert!(nothing_kept_is_fine(Ok(())).is_ok());
    }

    #[test]
    fn a_portable_copys_passwords_go_by_a_name_of_its_own() {
        let installed = secrets::target("nas");
        assert!(installed.ends_with("/remote/nas"), "{installed}");
        let _pretended = crate::portable::testing::as_portable(r"E:\Glint");
        let portable = secrets::target("nas");
        assert!(portable.ends_with(" portable-test/remote/nas"), "{portable}");
        assert_ne!(portable, installed);
    }

    #[test]
    fn a_portable_copys_passwords_are_forgotten_until_they_are_to_be_kept() {
        assert!(
            !forgets_passwords() && keep_all(true).is_err(),
            "an installed copy's stay"
        );
        let folder = std::env::temp_dir().join(format!("glint-keep-{}", std::process::id()));
        let _pretended = crate::portable::testing::as_portable(&folder);
        let id = format!("keep-{}", std::process::id());
        let read = || secrets::read(&id).ok().flatten();
        assert!(forgets_passwords());
        secrets::write(&id, "pa55").unwrap();
        for keep in [true, false] {
            keep_all(keep).unwrap();
            assert_eq!((forgets_passwords(), read().as_deref()), (!keep, Some("pa55")));
        }
        secrets::delete(&id).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_a_secret_credential_manager_does_not_have_is_no_secret() {
        let failed = |code| {
            Err(WindowsError {
                code,
                message: String::new(),
            })
        };
        assert!(matches!(secrets::kept(failed(ERROR_NOT_FOUND.to_hresult())), Ok(None)));
        assert!(matches!(
            secrets::kept(failed(E_ACCESSDENIED)),
            Err(SecretError::Unreadable(e)) if e.code == E_ACCESSDENIED
        ));
        assert!(matches!(secrets::kept(Ok(vec![0xFF, 0xFE])), Err(SecretError::NotText)));
        assert_eq!(
            secrets::kept(Ok(b"pa55".to_vec())).ok().flatten().as_deref(),
            Some("pa55")
        );
        assert_eq!(secrets::kept(Ok(Vec::new())).ok().flatten().as_deref(), Some(""));
    }
}
