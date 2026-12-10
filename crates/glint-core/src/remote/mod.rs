//! Remote connections: Windows shares (`\\nas\photos`), signed in to with Windows' own SMB client (smb.rs). The app
//! sends its connections, without their passwords, at start and whenever they change ([`remote_configure`]);
//! Windows Credential Manager keeps the passwords (`"<app>/remote/<id>"`).

pub mod smb;

use crate::host::async_runtime::spawn_blocking;
use crate::shell::WindowsError;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

/// A connection to a Windows share, as the app's settings have it (no password).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connection {
    /// The connection's identifier. Names its secret in Credential Manager.
    pub id: String,
    /// The share's address, as typed (`\\nas\photos`, `smb://nas/photos`).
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
    // A share whose connection went or now names another share or user is signed out of (outside the lock: Windows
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
    // The share signs in again with the new password.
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
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    match deleted {
        Err(e) if e.code == ERROR_NOT_FOUND.to_hresult() => Ok(()),
        other => other,
    }
}

/// Whether a connection has a secret kept.
#[must_use]
pub fn remote_secret_saved(id: &str) -> bool {
    secrets::read(id).is_some()
}

/// Tries a connection as it's typed (with `secret`, or the one kept when there's none): counts what's at its top, or
/// says why it didn't connect. Windows' sign-in waits on the network: off the async threads.
///
/// # Errors
///
/// When the connection names no share, Windows refuses the sign-in or can't read the share's top (see `smb::test`), or
/// the task fails.
pub async fn remote_test(connection: Connection, secret: Option<String>) -> Result<smb::Connected, smb::TestError> {
    let secret = secret.unwrap_or_else(|| secrets::read(&connection.id).unwrap_or_default());
    spawn_blocking(move || smb::test(&connection, &secret)).await?
}

/// The app's name, for its secrets' names in Credential Manager (a test copy's stay apart).
/// Set once at start ([`init`]).
static APP: OnceLock<String> = OnceLock::new();

/// Sets the app's name once at start. A second call changes nothing.
pub fn init(app: &str) {
    let _ = APP.set(app.to_string());
}

/// Connections' secrets, in Windows Credential Manager as generic credentials `"<app>/remote/<id>"`.
pub(crate) mod secrets {
    use super::WindowsError;
    use glint_win::security::credentials;

    /// A connection's credential's name.
    pub(crate) fn target(id: &str) -> String {
        format!("{}/remote/{id}", super::APP.get().map_or("Glint", String::as_str))
    }

    /// Keeps the secret of connection `id` in Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager can't keep the secret.
    pub(crate) fn write(id: &str, secret: &str) -> Result<(), WindowsError> {
        write_target(&target(id), secret)
    }

    pub(crate) fn read(id: &str) -> Option<String> {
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
        credentials::write(target, user, secret.as_bytes()).map_err(WindowsError::from)
    }

    pub(crate) fn read_target(target: &str) -> Option<String> {
        String::from_utf8(credentials::read(target).ok()?).ok()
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
    use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_NOT_FOUND};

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
}
