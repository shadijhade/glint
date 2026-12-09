//! Whether a file's Authenticode signature holds, as Windows checks it (`WinVerifyTrust`), offline: no
//! revocation lists are fetched, so it answers in milliseconds, with or without a network. A file with
//! no signature of its own may be signed in one of Windows' catalogs (Windows' own files mostly are),
//! looked up by the file's hash.

use glint_win::security::trust::{self, Verdict};
use std::path::Path;

/// Whether a signature holds, as Windows answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// The signature holds.
    Valid,
    /// The file has no signature.
    Unsigned,
    /// Changed since it was signed, or a damaged signature.
    Invalid,
    /// By a certificate Windows doesn't trust.
    Untrusted,
    /// The certificate has expired.
    Expired,
    /// The certificate was revoked.
    Revoked,
    /// Any other answer.
    #[default]
    Unknown,
}

/// What Windows says about a file's signature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signature {
    /// Whether it holds, and if not why.
    pub state: State,
    /// Signed in a Windows catalog rather than in the file itself.
    pub catalog: bool,
    /// Who signed it (its certificate's name), and who issued that certificate.
    pub signer: Option<String>,
    /// The certificate's issuer.
    pub issuer: Option<String>,
    /// When it was signed, by its timestamp (ms), when it has one.
    pub signed_at: Option<i64>,
    /// What Windows said, when it doesn't hold.
    pub detail: Option<String>,
}

const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B_0001_u32.cast_signed();
const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B_0003_u32.cast_signed();
const TRUST_E_SUBJECT_NOT_TRUSTED: i32 = 0x800B_0004_u32.cast_signed();
const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32.cast_signed();
const CERT_E_EXPIRED: i32 = 0x800B_0101_u32.cast_signed();
const CERT_E_UNTRUSTEDROOT: i32 = 0x800B_0109_u32.cast_signed();
const CERT_E_CHAINING: i32 = 0x800B_010A_u32.cast_signed();
const CERT_E_REVOKED: i32 = 0x800B_010C_u32.cast_signed();
const TRUST_E_EXPLICIT_DISTRUST: i32 = 0x800B_0111_u32.cast_signed();
const TRUST_E_BAD_DIGEST: i32 = 0x8009_6010_u32.cast_signed();
const CRYPT_E_BAD_MSG: i32 = 0x8009_200D_u32.cast_signed();
const CRYPT_E_SECURITY_SETTINGS: i32 = 0x8009_2026_u32.cast_signed();

/// What `WinVerifyTrust`'s answer means.
fn state_of(status: i32) -> State {
    match status {
        0 => State::Valid,
        TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => State::Unsigned,
        TRUST_E_BAD_DIGEST | CRYPT_E_BAD_MSG => State::Invalid,
        CERT_E_EXPIRED => State::Expired,
        CERT_E_REVOKED => State::Revoked,
        CERT_E_UNTRUSTEDROOT
        | CERT_E_CHAINING
        | TRUST_E_EXPLICIT_DISTRUST
        | TRUST_E_SUBJECT_NOT_TRUSTED
        | CRYPT_E_SECURITY_SETTINGS => State::Untrusted,
        _ => State::Unknown,
    }
}

/// Checks the signature of the file at `path`. A file with none of its own gets its catalog signature when one covers it,
/// except files over 100 MB. Blocks while Windows reads the file.
#[must_use]
pub fn verify(path: &Path) -> Signature {
    let own = signature(trust::verify_file(path), false);
    // A catalog is found by the whole file's hash: past 100 MB that's slow, and Windows' own
    // files that big are signed in themselves.
    if own.state != State::Unsigned || std::fs::metadata(path).is_ok_and(|m| m.len() > CATALOG_LIMIT) {
        return own;
    }
    trust::verify_in_catalog(path).map_or_else(
        || Signature {
            state: State::Unsigned,
            ..Default::default()
        },
        |verdict| signature(verdict, true),
    )
}

const CATALOG_LIMIT: u64 = 100 << 20;

/// What `WinVerifyTrust` answered, for a signature in a Windows catalog (`catalog`) or in the file itself.
fn signature(verdict: Verdict, catalog: bool) -> Signature {
    let status = verdict.status.0;
    Signature {
        state: state_of(status),
        catalog,
        signer: verdict.signer,
        issuer: verdict.issuer,
        signed_at: verdict.signed_at.map(shadui_index::proto::unix_ms),
        detail: (status != 0).then(|| verdict.status.message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_windows_signs_from_what_it_doesnt() {
        // Windows' own: signed, by Microsoft (in a catalog or in the file).
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let kernel32 = verify(Path::new(&format!(r"{windows}\System32\kernel32.dll")));
        assert_eq!(kernel32.state, State::Valid, "{kernel32:?}");
        assert!(
            kernel32.signer.as_deref().is_some_and(|s| s.contains("Microsoft")),
            "{kernel32:?}"
        );
        assert!(kernel32.issuer.is_some());

        let dir = std::env::temp_dir().join(format!("glint-sign-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plain = dir.join("plain.exe");
        std::fs::write(&plain, b"MZ not really a program").unwrap();
        assert_eq!(verify(&plain).state, State::Unsigned);

        // A program signed in itself (Edge, as Windows ships it; Windows' own are in catalogs), changed
        // after it was signed: the signature no longer holds.
        let x86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
        let signed = format!(r"{x86}\Microsoft\Edge\Application\msedge.exe");
        if std::path::Path::new(&signed).exists() {
            let original = verify(Path::new(&signed));
            assert!(
                original.state == State::Valid && !original.catalog && original.signed_at.is_some(),
                "{original:?}"
            );
            let mut bytes = std::fs::read(&signed).unwrap();
            let middle = bytes.len() / 2;
            bytes[middle] ^= 0xFF;
            let changed = dir.join("changed.exe");
            std::fs::write(&changed, bytes).unwrap();
            let after = verify(&changed);
            assert_eq!(after.state, State::Invalid, "{signed}: {after:?}");
            assert!(after.signer.is_some() && after.detail.is_some(), "{after:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tells_what_windows_answered() {
        assert_eq!(state_of(0), State::Valid);
        assert_eq!(state_of(TRUST_E_NOSIGNATURE), State::Unsigned);
        assert_eq!(state_of(TRUST_E_BAD_DIGEST), State::Invalid);
        assert_eq!(state_of(CERT_E_UNTRUSTEDROOT), State::Untrusted);
    }
}
