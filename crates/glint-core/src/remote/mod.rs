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
    pub id: String,
    /// The share's address, as typed (`\\nas\photos`, `smb://nas/photos`).
    pub endpoint: String,
    /// The user name to sign in with: "" for this account, or what Windows keeps for the server.
    pub user: String,
}

/// The connections the app has.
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

/// Tries a connection as it's typed (with `secret`, or the one kept when there's none): says what's at its top, or
/// why it didn't connect. Windows' sign-in waits on the network: off the async threads.
///
/// # Errors
///
/// When the connection names no share, Windows refuses the sign-in or can't read the share's top (see `smb::test`), or
/// the task fails.
pub async fn remote_test(connection: Connection, secret: Option<String>) -> Result<String, smb::TestError> {
    let secret = secret.unwrap_or_else(|| secrets::read(&connection.id).unwrap_or_default());
    spawn_blocking(move || smb::test(&connection, &secret)).await?
}

/// The app's name, for its secrets' names in Credential Manager (a test copy's stay apart).
static APP: OnceLock<String> = OnceLock::new();

pub fn init(app: &str) {
    let _ = APP.set(app.to_string());
}

/// Connections' secrets, in Windows Credential Manager as generic credentials `"<app>/remote/<id>"`.
pub(crate) mod secrets {
    use super::WindowsError;
    use windows::Win32::Foundation::E_INVALIDARG;
    use windows::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
    };
    use windows::core::{HSTRING, PWSTR};

    /// A connection's credential's name.
    pub fn target(id: &str) -> String {
        format!("{}/remote/{id}", super::APP.get().map_or("Glint", String::as_str))
    }

    /// Keeps the secret of connection `id` in Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager can't keep the secret.
    pub fn write(id: &str, secret: &str) -> Result<(), WindowsError> {
        write_target(&target(id), secret)
    }

    pub fn read(id: &str) -> Option<String> {
        read_target(&target(id))
    }

    /// Deletes the secret of connection `id` from Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager can't delete the entry (it has none for `id`, say).
    pub fn delete(id: &str) -> Result<(), WindowsError> {
        delete_target(&target(id))
    }

    /// Keeps `secret` in Credential Manager under `target`.
    ///
    /// # Errors
    ///
    /// When `secret` is too long for a credential, or Credential Manager can't keep it.
    pub fn write_target(target: &str, secret: &str) -> Result<(), WindowsError> {
        let user = HSTRING::from(target.rsplit('/').next().unwrap_or(target));
        let target = HSTRING::from(target);
        let blob = secret.as_bytes().to_vec();
        let blob_size = u32::try_from(blob.len()).map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_ptr().cast_mut()),
            CredentialBlobSize: blob_size,
            CredentialBlob: blob.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_ptr().cast_mut()),
            ..Default::default()
        };
        // SAFETY: `target`, `user` and `blob` outlive the call, which copies them: the two names end in a NUL and the
        // blob goes with its length. The `*mut` casts are what the structure asks for; `CredWriteW` only reads.
        unsafe { CredWriteW(&raw const credential, 0) }.map_err(WindowsError::from)
    }

    pub fn read_target(target: &str) -> Option<String> {
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the target is a NUL-terminated `HSTRING` that lives until the call returns; `found` is a local the
        // call writes.
        unsafe { CredReadW(&HSTRING::from(target), CRED_TYPE_GENERIC, None, &raw mut found) }.ok()?;
        // SAFETY: `CredReadW` succeeded, so `found` points to a credential Windows allocated, valid until `CredFree`
        // below.
        let credential = unsafe { &*found };
        // A credential saved with no secret has no blob to point to.
        let bytes = if credential.CredentialBlob.is_null() {
            Vec::new()
        } else {
            // SAFETY: the blob isn't null, and is `CredentialBlobSize` bytes of that same allocation.
            unsafe { std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize) }
                .to_vec()
        };
        // SAFETY: `found` is the credential `CredReadW` allocated; the secret was copied, nothing reads it after
        // this, and it is freed once.
        unsafe { CredFree(found as *const std::ffi::c_void) };
        String::from_utf8(bytes).ok()
    }

    /// Deletes the entry `target` from Credential Manager.
    ///
    /// # Errors
    ///
    /// When Credential Manager has no entry for `target`, or can't delete it.
    pub fn delete_target(target: &str) -> Result<(), WindowsError> {
        // SAFETY: the target is a NUL-terminated `HSTRING` that lives until the call returns.
        unsafe { CredDeleteW(&HSTRING::from(target), CRED_TYPE_GENERIC, None) }.map_err(WindowsError::from)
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
