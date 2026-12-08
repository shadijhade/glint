//! Security: this process's integrity level, which decides where Windows lets it write, CNG's hashes, the
//! credentials Credential Manager keeps, and Authenticode signatures.

pub mod credentials;
pub mod cryptography;
pub mod trust;

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    PSID, SECURITY_MANDATORY_LABEL_AUTHORITY, SID, SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ADJUST_DEFAULT,
    TOKEN_MANDATORY_LABEL, TokenIntegrityLevel,
};
use windows::Win32::System::SystemServices::{SE_GROUP_INTEGRITY, SECURITY_MANDATORY_LOW_RID, SID_REVISION};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Lowers this process to low integrity, for good. Windows still lets it read what the person's programs can, but lets
/// it write only where low-integrity programs may: not the person's files, their registry or their other programs.
///
/// # Errors
///
/// When the process's token can't be opened or lowered to low integrity.
pub fn lower_integrity() -> Result<(), CallError> {
    let mut low = SID {
        Revision: SID_REVISION.to_le_bytes()[0],
        SubAuthorityCount: 1,
        IdentifierAuthority: SECURITY_MANDATORY_LABEL_AUTHORITY,
        SubAuthority: [SECURITY_MANDATORY_LOW_RID.cast_unsigned()],
    };
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: PSID((&raw mut low).cast()),
            Attributes: SE_GROUP_INTEGRITY.cast_unsigned(),
        },
    };
    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle needs no closing, and `token` is a live local the call fills in.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT, &raw mut token) }.named("OpenProcessToken")?;
    // SAFETY: a handle just opened, which nothing else owns or closes.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    // SAFETY: `token` is open. `label` and the SID it points to (whole, with its one sub-authority) outlive the call,
    // which only reads them.
    unsafe {
        SetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenIntegrityLevel,
            (&raw const label).cast(),
            size_u32::<TOKEN_MANDATORY_LABEL>() + size_u32::<SID>(),
        )
    }
    .named("SetTokenInformation")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// The file the lowered process tries, which the test that starts it names.
    const FILE: &str = "GLINT_WIN_TEST_LOWERED";

    /// The process the test below starts: not a test of its own, so it does nothing when run as one.
    #[test]
    #[ignore = "the process another test starts"]
    fn lowered_process() {
        let Some(file) = std::env::var_os(FILE).map(PathBuf::from) else {
            return;
        };
        lower_integrity().unwrap();
        let read = std::fs::read(&file).is_ok();
        let written = std::fs::write(&file, "changed").is_ok();
        std::process::exit(i32::from(read) | (i32::from(written) << 1));
    }

    #[test]
    fn a_process_at_low_integrity_reads_the_files_it_could_but_cannot_change_them() {
        let dir = std::env::temp_dir().join(format!("glint-win-low-integrity-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("file.txt");
        std::fs::write(&file, "as it was").unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--ignored", "security::tests::lowered_process"])
            .env(FILE, &file)
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(1), "read, and not written");
        assert_eq!(std::fs::read(&file).unwrap(), b"as it was");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
