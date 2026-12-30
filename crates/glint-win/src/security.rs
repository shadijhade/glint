//! Security: the user this process runs as and a file's or a pipe's owner, the integrity level of a pipe and of this
//! process, which decides where Windows lets it write, the rights of an ordinary program, the rights a folder gives its
//! items, who may do what with an item, CNG's hashes, the credentials Credential Manager keeps, passwords that are
//! encrypted in memory, and Authenticode signatures.

pub mod credentials;
pub mod cryptography;
pub mod inheritance;
pub(crate) mod ordinary;
mod rights;
pub mod secret;
pub mod trust;

pub use rights::{Extent, Right, Rights, rights};

use crate::error::{CallError, Named};
use crate::text::{wide, wide_path};
use glint_num::size_u32;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows::Win32::Foundation::{HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW,
    GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    ACL, GetAce, GetTokenInformation, LABEL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    PSID, SECURITY_MANDATORY_LABEL_AUTHORITY, SECURITY_MAX_SID_SIZE, SID, SID_AND_ATTRIBUTES,
    SYSTEM_MANDATORY_LABEL_ACE, SetTokenInformation, TOKEN_ACCESS_MASK, TOKEN_ADJUST_DEFAULT, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TOKEN_USER, TokenIntegrityLevel, TokenUser,
};
use windows::Win32::System::SystemServices::{
    SE_GROUP_INTEGRITY, SECURITY_MANDATORY_LOW_RID, SECURITY_MANDATORY_MEDIUM_RID, SID_REVISION,
    SYSTEM_MANDATORY_LABEL_ACE_TYPE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{Owned, PCWSTR, PWSTR};

/// Opens this process's token.
///
/// # Errors
///
/// When Windows won't open it with `access`.
fn process_token(access: TOKEN_ACCESS_MASK) -> Result<OwnedHandle, CallError> {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle needs no closing, and `token` is a live local the call fills in.
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &raw mut token) }.named("OpenProcessToken")?;
    // SAFETY: a handle just opened, which nothing else owns or closes.
    Ok(unsafe { OwnedHandle::from_raw_handle(token.0) })
}

/// Who owns something and who may do what with it, as Windows' calls take that. It is freed when dropped.
pub(crate) struct Descriptor(Owned<HLOCAL>);

impl Descriptor {
    /// The one that `text` says, in the language Windows writes them in: `O:SYD:(A;;GA;;;SY)`.
    ///
    /// # Errors
    ///
    /// When Windows can't read it.
    pub(crate) fn read(text: &str) -> Result<Self, CallError> {
        let text = wide(text);
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `text` ends in a zero and outlives the call, and `descriptor` is a live local that it fills in.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(text.as_ptr()),
                SDDL_REVISION_1,
                &raw mut descriptor,
                None,
            )
        }
        .named("ConvertStringSecurityDescriptorToSecurityDescriptorW")?;
        // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
        Ok(Self(unsafe { Owned::new(HLOCAL(descriptor.0)) }))
    }

    /// Where it is, for as long as this lives.
    pub(crate) fn as_ptr(&self) -> PSECURITY_DESCRIPTOR {
        PSECURITY_DESCRIPTOR(self.0.0)
    }
}

/// `sid` as text, such as `S-1-5-18`.
///
/// # Safety
///
/// `sid` must point to a valid SID.
///
/// # Errors
///
/// When Windows can't write it out.
#[expect(clippy::disallowed_methods, reason = "a SID is written in ASCII")]
unsafe fn sid_text(sid: PSID) -> Result<String, CallError> {
    let mut text = PWSTR::null();
    // SAFETY: `sid` is valid by this function's contract, and `text` is a live local the call fills in.
    unsafe { ConvertSidToStringSidW(sid, &raw mut text) }.named("ConvertSidToStringSidW")?;
    // SAFETY: the call allocated `text` with `LocalAlloc`, and nothing else frees it.
    let _memory = unsafe { Owned::new(HLOCAL(text.0.cast())) };
    // SAFETY: the call succeeded, so `text` ends in a zero. `_memory` frees it after this.
    Ok(String::from_utf16_lossy(unsafe { text.as_wide() }))
}

/// The SID of the user this process runs as, such as `S-1-5-21-…-1001`.
///
/// # Errors
///
/// When the process's token can't be opened or read.
pub fn user_sid() -> Result<String, CallError> {
    /// A `TOKEN_USER` and room for the longest SID, which its pointer refers to (winnt.h's `SE_TOKEN_USER`).
    #[repr(C)]
    struct TokenUserAndSid {
        user: TOKEN_USER,
        sid: [u8; SECURITY_MAX_SID_SIZE as usize],
    }
    let token = process_token(TOKEN_QUERY)?;
    let mut info = TokenUserAndSid {
        user: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    let mut len = 0;
    // SAFETY: `token` is open. `info` is a live local of the size passed, which starts with the `TOKEN_USER` the call
    // fills in, and `len` is one too.
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some((&raw mut info).cast()),
            size_u32::<TokenUserAndSid>(),
            &raw mut len,
        )
    }
    .named("GetTokenInformation")?;
    // SAFETY: the call succeeded, so the pointer refers to a valid SID in `info`, which is still alive.
    unsafe { sid_text(info.user.User.Sid) }
}

/// The SID of the owner of the file or folder at `path`.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows won't say whose it is.
pub fn owner_sid(path: &Path) -> Result<String, CallError> {
    let path = wide_path(path);
    let (mut owner, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: `path` ends in a zero and outlives the call. `owner` and `descriptor` are live locals it fills in.
    unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            &raw mut descriptor,
        )
    }
    .ok()
    .named("GetNamedSecurityInfoW")?;
    // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
    let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
    // SAFETY: the call succeeded, so `owner` points to a valid SID in the descriptor, which `_memory` frees after this.
    unsafe { sid_text(owner) }
}

/// The SID of the owner of a pipe that is open.
///
/// # Errors
///
/// When it was opened without the right to ask, or Windows won't say whose it is.
pub fn owner_of(pipe: impl AsHandle) -> Result<String, CallError> {
    let pipe = pipe.as_handle();
    let (mut owner, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the pipe is open as long as its borrow. `owner` and `descriptor` are live locals that the call fills in.
    unsafe {
        GetSecurityInfo(
            HANDLE(pipe.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            Some(&raw mut descriptor),
        )
    }
    .ok()
    .named("GetSecurityInfo")?;
    // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
    let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
    // SAFETY: the call succeeded, so `owner` points to a valid SID in the descriptor, which `_memory` frees after this.
    unsafe { sid_text(owner) }
}

/// Whether a pipe that is open has medium integrity or more, as what the person's own programs make has. A pipe of a
/// program with less, such as one that was lowered because it reads what others wrote, belongs to the same user, but
/// Windows writes the lower level on it. On all others it writes none, and that counts as medium.
///
/// # Errors
///
/// When it was opened without the right to ask, or Windows won't say its level.
pub fn has_medium_integrity(pipe: impl AsHandle) -> Result<bool, CallError> {
    let pipe = pipe.as_handle();
    let (mut labels, mut descriptor) = (std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the pipe is open as long as its borrow. `labels` and `descriptor` are live locals that the call fills in.
    unsafe {
        GetSecurityInfo(
            HANDLE(pipe.as_raw_handle()),
            SE_KERNEL_OBJECT,
            LABEL_SECURITY_INFORMATION,
            None,
            None,
            None,
            Some(&raw mut labels),
            Some(&raw mut descriptor),
        )
    }
    .ok()
    .named("GetSecurityInfo")?;
    // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
    let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
    // SAFETY: the call succeeded, so `labels` points to a list in the descriptor, or to nothing where there is none.
    let count = unsafe { labels.as_ref() }.map_or(0, |list| u32::from(list.AceCount));
    for index in 0..count {
        let mut label = std::ptr::null_mut();
        // SAFETY: the list is a valid one with more than `index` entries, and `label` is a live local that the call
        // fills in.
        unsafe { GetAce(labels, index, &raw mut label) }.named("GetAce")?;
        let label = label.cast::<SYSTEM_MANDATORY_LABEL_ACE>();
        // SAFETY: the call succeeded, so `label` points to an entry of the list, and each begins with this header.
        if u32::from(unsafe { (*label).Header.AceType }) != SYSTEM_MANDATORY_LABEL_ACE_TYPE {
            continue;
        }
        // SAFETY: from there on an entry of this kind holds a valid SID, which `_memory` frees after this.
        let sid = unsafe { sid_text(PSID((&raw mut (*label).SidStart).cast())) }?;
        let level = sid.strip_prefix("S-1-16-").and_then(|level| level.parse::<u32>().ok());
        return Ok(level.is_some_and(|level| level >= SECURITY_MANDATORY_MEDIUM_RID.cast_unsigned()));
    }
    Ok(true)
}

/// Lowers this process to low integrity, for good. Windows still lets it read what the person's programs can, but lets
/// it write only where low-integrity programs may: not the person's files, their registry or their other programs.
///
/// # Errors
///
/// When the process's token can't be opened or lowered to low integrity.
pub fn lower_integrity() -> Result<(), CallError> {
    set_integrity(&process_token(TOKEN_ADJUST_DEFAULT)?, SECURITY_MANDATORY_LOW_RID)
}

/// Gives `token` the integrity `level`, one of Windows' `SECURITY_MANDATORY_…_RID`.
///
/// # Errors
///
/// When the token wasn't opened for that, or has less now.
fn set_integrity(token: &OwnedHandle, level: i32) -> Result<(), CallError> {
    let mut sid = SID {
        Revision: SID_REVISION.to_le_bytes()[0],
        SubAuthorityCount: 1,
        IdentifierAuthority: SECURITY_MANDATORY_LABEL_AUTHORITY,
        SubAuthority: [level.cast_unsigned()],
    };
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: PSID((&raw mut sid).cast()),
            Attributes: SE_GROUP_INTEGRITY.cast_unsigned(),
        },
    };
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
    fn a_new_folder_is_the_users_or_the_administrators() {
        let dir = std::env::temp_dir().join(format!("glint-win-owner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (user, owner) = (user_sid().unwrap(), owner_sid(&dir).unwrap());
        std::fs::remove_dir(&dir).unwrap();
        assert!(user.starts_with("S-1-5-"), "{user}");
        // What an elevated process makes belongs to the administrators, where Windows is set so.
        assert!(owner == user || owner == "S-1-5-32-544", "{owner}");
        assert!(owner_sid(&dir).is_err(), "nothing is there any more");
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
