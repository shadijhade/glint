//! Generic credentials, which Credential Manager keeps for this user.

use crate::error::{CallError, Named};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Security::Credentials::{
    CRED_PERSIST, CRED_PERSIST_LOCAL_MACHINE, CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
    CredFree, CredReadW, CredWriteW,
};
use windows::core::{HSTRING, PWSTR};

/// A credential `CredReadW` allocated, freed when dropped.
struct Found(*mut CREDENTIALW);

impl Found {
    /// The generic credential `target`.
    ///
    /// # Errors
    ///
    /// When Credential Manager has no such credential, or can't read it.
    fn of(target: &str) -> Result<Self, CallError> {
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the target is a NUL-terminated `HSTRING` that lives until the call returns, and `found` is a local
        // the call writes.
        unsafe { CredReadW(&HSTRING::from(target), CRED_TYPE_GENERIC, None, &raw mut found) }.named("CredReadW")?;
        Ok(Self(found))
    }

    fn credential(&self) -> &CREDENTIALW {
        // SAFETY: `CredReadW` succeeded (`of`), so the pointer is to a credential Windows allocated, which stays valid
        // until `drop` frees it, and the reference borrows `self`.
        unsafe { &*self.0 }
    }
}

impl Drop for Found {
    fn drop(&mut self) {
        // SAFETY: the credential is one `CredReadW` allocated, and nothing reads it after this frees it, once.
        unsafe { CredFree(self.0.cast_const().cast()) };
    }
}

/// How long Credential Manager keeps a credential, for this user on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasting {
    /// Until it is deleted.
    UntilDeleted,
    /// Until the user signs out.
    UntilSignOut,
}

impl Lasting {
    const fn persist(self) -> CRED_PERSIST {
        match self {
            Self::UntilDeleted => CRED_PERSIST_LOCAL_MACHINE,
            Self::UntilSignOut => CRED_PERSIST_SESSION,
        }
    }
}

/// Keeps `secret` as the generic credential `target`, under the user name `user`, for as long as `lasting` says.
///
/// # Errors
///
/// When `secret` is too long for a credential, or Credential Manager can't keep it.
pub fn write(target: &str, user: &str, secret: &[u8], lasting: Lasting) -> Result<(), CallError> {
    let (target, user) = (HSTRING::from(target), HSTRING::from(user));
    // A secret longer than a u32 counts is one CredWriteW can't be given.
    let size = u32::try_from(secret.len())
        .map_err(|_| windows::core::Error::from(E_INVALIDARG))
        .named("CredWriteW")?;
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_ptr().cast_mut()),
        CredentialBlobSize: size,
        CredentialBlob: secret.as_ptr().cast_mut(),
        Persist: lasting.persist(),
        UserName: PWSTR(user.as_ptr().cast_mut()),
        ..Default::default()
    };
    // SAFETY: `target`, `user` and `secret` outlive the call, which copies them: the two names end in a NUL and the
    // secret goes with its length. The `*mut` casts are what the structure asks for; `CredWriteW` only reads.
    unsafe { CredWriteW(&raw const credential, 0) }.named("CredWriteW")
}

/// The secret of the generic credential `target`.
///
/// # Errors
///
/// When Credential Manager has no such credential, or can't read it.
pub fn read(target: &str) -> Result<Vec<u8>, CallError> {
    let found = Found::of(target)?;
    let credential = found.credential();
    // A credential saved with no secret has no blob to point to.
    if credential.CredentialBlob.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: the blob isn't null, and is `CredentialBlobSize` bytes of that same allocation.
    let secret =
        unsafe { std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize) };
    Ok(secret.to_vec())
}

/// Deletes the generic credential `target`.
///
/// # Errors
///
/// When Credential Manager has no such credential, or can't delete it.
pub fn delete(target: &str) -> Result<(), CallError> {
    // SAFETY: the target is a NUL-terminated `HSTRING` that lives until the call returns.
    unsafe { CredDeleteW(&HSTRING::from(target), CRED_TYPE_GENERIC, None) }.named("CredDeleteW")
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_NOT_FOUND;

    /// A credential a test keeps, deleted when dropped, so that a test that fails leaves none behind.
    struct Kept(String);

    impl Kept {
        fn lasting(&self) -> CRED_PERSIST {
            Found::of(&self.0).unwrap().credential().Persist
        }
    }

    impl Drop for Kept {
        fn drop(&mut self) {
            let _ = delete(&self.0);
        }
    }

    #[test]
    fn a_secret_is_kept_read_back_and_deleted() {
        let kept = Kept(format!("GlintWinTests/credentials-{}", std::process::id()));
        for lasting in [Lasting::UntilSignOut, Lasting::UntilDeleted] {
            write(&kept.0, "credentials", b"a secret", lasting).unwrap();
            assert_eq!(read(&kept.0).unwrap(), b"a secret");
            assert_eq!(kept.lasting(), lasting.persist());
            write(&kept.0, "credentials", b"", lasting).unwrap();
            assert_eq!(read(&kept.0).unwrap(), b"");
            delete(&kept.0).unwrap();
            let not_found = Some(ERROR_NOT_FOUND.to_hresult());
            assert_eq!(read(&kept.0).err().map(|error| error.code()), not_found);
            assert_eq!(delete(&kept.0).err().map(|error| error.code()), not_found);
        }
    }
}
