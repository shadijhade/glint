//! Authenticode signatures, as `WinVerifyTrust` checks them offline: no revocation lists are fetched, so it answers in
//! milliseconds, with or without a network. A file with no signature of its own may be signed in one of Windows'
//! catalogs, found by the file's hash.

use crate::text::wide;
use glint_num::size_u32;
use std::fmt::Write as _;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows::Win32::Foundation::{FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Cryptography::Catalog::{
    CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2, CryptCATAdminEnumCatalogFromHash,
    CryptCATAdminReleaseCatalogContext, CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
};
use windows::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_ISSUER_FLAG, CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
    WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::core::{HRESULT, PCWSTR, w};

/// What `WinVerifyTrust` answered for a signature, and who signed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Success when the signature holds, or why it doesn't.
    pub status: HRESULT,
    /// Who signed it: its certificate's name.
    pub signer: Option<String>,
    /// Who issued the signer's certificate.
    pub issuer: Option<String>,
    /// When it was signed, by its timestamp, in a `FILETIME`'s 100 ns ticks, when it has one.
    pub signed_at: Option<i64>,
}

/// Checks the signature in the file at `path`.
#[must_use]
pub fn verify_file(path: &Path) -> Verdict {
    // Windows opens the path itself only when it is shorter than MAX_PATH, so the file goes as a handle when std,
    // which opens a longer one, can open it.
    let opened = std::fs::File::open(path).ok();
    let path = wide(path);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_u32::<WINTRUST_FILE_INFO>(),
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: opened
            .as_ref()
            .map_or_else(HANDLE::default, |opened| HANDLE(opened.as_raw_handle())),
        ..Default::default()
    };
    let data = WINTRUST_DATA {
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &raw mut file },
        ..Default::default()
    };
    // SAFETY: `data` points to `file`, a local with its size set, and `file` to `path`, a NUL-terminated path, and to
    // `opened`'s handle when it is set: all outlive the call.
    unsafe { check(data) }
}

/// Checks the file at `path` against the Windows catalog that lists its hash, in SHA-256 catalogs and then SHA-1 ones.
/// `None` when the file can't be opened, or no catalog lists it.
#[must_use]
pub fn verify_in_catalog(path: &Path) -> Option<Verdict> {
    let file = std::fs::File::open(path).ok()?;
    let handle = HANDLE(file.as_raw_handle());
    let path = wide(path);
    for algorithm in [w!("SHA256"), w!("SHA1")] {
        let mut admin = 0isize;
        // SAFETY: `admin` is a local the call writes, and the algorithm's name a NUL-terminated literal.
        if unsafe { CryptCATAdminAcquireContext2(&raw mut admin, None, algorithm, None, None) }.is_err() {
            continue;
        }
        let mut found = None;
        let mut size = 0u32;
        // SAFETY: `admin` was just acquired and `handle` is the open `file`'s; with no buffer the call only writes the
        // hash's size to `size`.
        let _ = unsafe { CryptCATAdminCalcHashFromFileHandle2(admin, handle, &raw mut size, None, None) };
        let mut hash = vec![0u8; size as usize];
        if size > 0
            // SAFETY: as above, and `hash` is `size` bytes long, as `size` tells the call.
            && unsafe { CryptCATAdminCalcHashFromFileHandle2(admin, handle, &raw mut size, Some(hash.as_mut_ptr()), None) }
                .is_ok()
        {
            // SAFETY: `admin` is still held, and the hash goes as a slice.
            let catalog = unsafe { CryptCATAdminEnumCatalogFromHash(admin, &hash, None, None) };
            if catalog != 0 {
                let mut info = CATALOG_INFO {
                    cbStruct: size_u32::<CATALOG_INFO>(),
                    ..Default::default()
                };
                // SAFETY: `catalog` was just returned for `admin` (not zero, checked), and `info` is a local with its
                // size set.
                if unsafe { CryptCATCatalogInfoFromContext(catalog, &raw mut info, 0) }.is_ok() {
                    // The catalog lists its members by their hash, in upper-case hex.
                    let tag = wide(hash.iter().fold(String::new(), |mut hex, b| {
                        let _ = write!(hex, "{b:02X}");
                        hex
                    }));
                    let mut member = WINTRUST_CATALOG_INFO {
                        cbStruct: size_u32::<WINTRUST_CATALOG_INFO>(),
                        pcwszCatalogFilePath: PCWSTR(info.wszCatalogFile.as_ptr()),
                        pcwszMemberTag: PCWSTR(tag.as_ptr()),
                        pcwszMemberFilePath: PCWSTR(path.as_ptr()),
                        hMemberFile: handle,
                        pbCalculatedFileHash: hash.as_mut_ptr(),
                        cbCalculatedFileHash: size,
                        hCatAdmin: admin,
                        ..Default::default()
                    };
                    let data = WINTRUST_DATA {
                        dwUnionChoice: WTD_CHOICE_CATALOG,
                        Anonymous: WINTRUST_DATA_0 {
                            pCatalog: &raw mut member,
                        },
                        ..Default::default()
                    };
                    // SAFETY: `data` points to `member`, a local with its size set, whose strings (`info`'s catalog
                    // path, `tag`, `path`) end in a NUL, whose hash is `hash` with its length, and whose file handle
                    // and `admin` are open: all outlive the call.
                    found = Some(unsafe { check(data) });
                }
                // SAFETY: `catalog` was returned for `admin`, and is released once, after its last use.
                let _ = unsafe { CryptCATAdminReleaseCatalogContext(admin, catalog, 0) };
            }
        }
        // SAFETY: `admin` was acquired above and is released once, after everything made from it.
        let _ = unsafe { CryptCATAdminReleaseContext(admin, 0) };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Runs `WinVerifyTrust` on `data`, what it checks already chosen, offline. Then reads who signed it and when, and lets
/// go of what it kept.
///
/// # Safety
///
/// What `data` points to (its file or catalog member, and the strings and the hash those point to) must be valid for
/// the call.
unsafe fn check(mut data: WINTRUST_DATA) -> Verdict {
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    data.cbStruct = size_u32::<WINTRUST_DATA>();
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE;
    let no_window = HWND(INVALID_HANDLE_VALUE.0);
    // SAFETY: `action` and `data` are locals, and what `data` points to is valid by this function's contract.
    let status = unsafe { WinVerifyTrust(no_window, &raw mut action, (&raw mut data).cast()) };
    let mut verdict = Verdict {
        status: HRESULT(status),
        signer: None,
        issuer: None,
        signed_at: None,
    };
    // SAFETY: what `WinVerifyTrust` kept for `data` lives until the close that ends this block. The provider data, the
    // signer and its two chains belong to it, and each is read only after its pointer is checked for null and its count
    // for one entry.
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        let signer = if provider.is_null() {
            std::ptr::null_mut()
        } else {
            WTHelperGetProvSignerFromChain(provider, 0, false, 0)
        };
        if let Some(signer) = signer.as_ref() {
            if signer.csCertChain > 0 && !signer.pasCertChain.is_null() {
                let cert = (*signer.pasCertChain).pCert;
                verdict.signer = name(cert, 0);
                verdict.issuer = name(cert, CERT_NAME_ISSUER_FLAG);
            }
            // The timestamp's counter-signature says when it was signed.
            if signer.csCounterSigners > 0 && !signer.pasCounterSigners.is_null() {
                verdict.signed_at = Some(ticks((*signer.pasCounterSigners).sftVerifyAsOf));
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(no_window, &raw mut action, (&raw mut data).cast());
    }
    verdict
}

/// A `FILETIME` as its count of 100 ns ticks.
fn ticks(time: FILETIME) -> i64 {
    (i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime)
}

/// A certificate's name, or with `CERT_NAME_ISSUER_FLAG` its issuer's.
///
/// # Safety
///
/// `cert` must be null or a certificate context that is valid for the call.
#[expect(clippy::disallowed_methods, reason = "a signer's name is text to show")]
unsafe fn name(cert: *const CERT_CONTEXT, flags: u32) -> Option<String> {
    if cert.is_null() {
        return None;
    }
    // SAFETY: `cert` isn't null (checked above) and is valid by this function's contract; with no buffer the call only
    // measures.
    let len = unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, flags, None, None) } as usize;
    if len <= 1 {
        return None;
    }
    let mut text = vec![0u16; len];
    // SAFETY: as above, and the buffer goes as a slice of the length the first call gave.
    unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, flags, None, Some(&mut text)) };
    // The length counts the closing zero.
    text.truncate(len - 1);
    Some(String::from_utf16_lossy(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use windows::Win32::Foundation::{TRUST_E_NOSIGNATURE, TRUST_E_SUBJECT_FORM_UNKNOWN};

    #[test]
    fn windows_own_files_are_signed_by_microsoft_and_a_file_made_here_is_not_signed() {
        let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let kernel32 = windows.join("System32").join("kernel32.dll");
        let own = verify_file(&kernel32);
        let verdict = if own.status.is_ok() {
            own
        } else {
            verify_in_catalog(&kernel32).expect("a catalog of Windows' lists kernel32.dll")
        };
        assert!(verdict.status.is_ok(), "{verdict:?}");
        assert!(
            verdict
                .signer
                .as_deref()
                .is_some_and(|signer| signer.contains("Microsoft")),
            "{verdict:?}"
        );
        assert!(verdict.issuer.is_some(), "{verdict:?}");

        let dir = std::env::temp_dir().join(format!("glint-win-trust-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plain = dir.join("plain.exe");
        std::fs::write(&plain, b"MZ not really a program").unwrap();
        let unsigned = verify_file(&plain);
        assert!(
            [TRUST_E_NOSIGNATURE, TRUST_E_SUBJECT_FORM_UNKNOWN].contains(&unsigned.status),
            "{unsigned:?}"
        );
        assert_eq!((unsigned.signer, unsigned.signed_at), (None, None));
        assert_eq!(verify_in_catalog(&plain), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_whose_path_is_past_max_path_is_read() {
        let top = std::env::temp_dir().join(format!("glint-win-trust-long-{}", std::process::id()));
        let dir = (0..6).fold(top.clone(), |dir, i| dir.join(format!("{i}{}", "d".repeat(50))));
        std::fs::create_dir_all(&dir).unwrap();
        let plain = dir.join("plain.exe");
        assert!(plain.as_os_str().len() > 260, "{}", plain.display());
        std::fs::write(&plain, b"MZ not really a program").unwrap();
        let unsigned = verify_file(&plain);
        std::fs::remove_dir_all(&top).unwrap();
        // Read and found unsigned, rather than not found.
        assert!(
            [TRUST_E_NOSIGNATURE, TRUST_E_SUBJECT_FORM_UNKNOWN].contains(&unsigned.status),
            "{unsigned:?}"
        );
    }
}
