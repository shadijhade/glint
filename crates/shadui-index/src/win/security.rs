//! Tokens, SIDs and security descriptors.

use super::{Handle, LocalMemory, os_error, wide};
use crate::num;
use std::io;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SE_PRIVILEGE_ENABLED, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_ACCESS_MASK,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

/// Opens this process's token.
///
/// # Errors
///
/// Any error from opening the token, such as `access` that the process doesn't have.
fn process_token(access: TOKEN_ACCESS_MASK) -> io::Result<Handle> {
    let mut token = HANDLE::default();
    // SAFETY: the process's own pseudo-handle; `token` is a local the call writes.
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &raw mut token) }.map_err(os_error)?;
    Ok(Handle(token))
}

/// Enables a privilege of this process by name, such as "`SeBackupPrivilege`". It can only enable one the process
/// already has.
///
/// # Errors
///
/// When the process's token can't be opened, `name` isn't a privilege Windows knows, or the token can't be adjusted.
pub fn enable_privilege(name: &str) -> io::Result<()> {
    let token = process_token(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY)?;
    let name = wide(name);
    let mut privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        ..Default::default()
    };
    let privilege = &mut privileges.Privileges[0];
    privilege.Attributes = SE_PRIVILEGE_ENABLED;
    // SAFETY: `name` ends in a NUL and outlives the call, and the LUID is a local.
    unsafe { LookupPrivilegeValueW(PCWSTR::null(), PCWSTR(name.as_ptr()), &raw mut privilege.Luid) }
        .map_err(os_error)?;
    // SAFETY: `token` is open, and `privileges` is a local that holds the one privilege it counts.
    unsafe { AdjustTokenPrivileges(token.0, false, Some(&raw const privileges), 0, None, None) }.map_err(os_error)
}

/// Whether this process runs with an administrator's full token (after the UAC prompt).
pub fn is_elevated() -> bool {
    let Ok(token) = process_token(TOKEN_QUERY) else {
        return false;
    };
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0;
    // SAFETY: `token` is open; `elevation` is a local of the size passed, the structure `TokenElevation` fills, and
    // `len` a local.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            num::size_u32::<TOKEN_ELEVATION>(),
            &raw mut len,
        )
    };
    ok.is_ok() && elevation.TokenIsElevated != 0
}

/// A SID as text ("S-1-5-…").
///
/// # Safety
/// `sid` must point to a valid SID.
///
/// # Errors
///
/// When Windows can't convert `sid`, or the text it gives isn't readable.
unsafe fn sid_string(sid: PSID) -> io::Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: `sid` is valid by this function's contract, and `text` is a local the call writes.
    unsafe { ConvertSidToStringSidW(sid, &raw mut text) }.map_err(os_error)?;
    let _memory = LocalMemory(text.0.cast());
    // SAFETY: the call succeeded, so `text` ends in a NUL. `_memory` frees it after this.
    unsafe { text.to_string() }.map_err(|_| io::Error::other("unreadable SID"))
}

/// A `TOKEN_USER` followed by room for the longest SID, which its pointer refers to (winnt.h's `SE_TOKEN_USER`).
#[repr(C)]
struct TokenUserAndSid {
    user: TOKEN_USER,
    sid: [u8; SECURITY_MAX_SID_SIZE as usize],
}

/// The user this process runs as, e.g. "S-1-5-21-…-1001".
///
/// # Errors
///
/// When the process's token can't be opened or read.
pub fn current_user_sid() -> io::Result<String> {
    let token = process_token(TOKEN_QUERY)?;
    let mut info = TokenUserAndSid {
        user: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    let mut len = 0;
    // SAFETY: `token` is open. `info` is a local of the size passed and starts with the `TOKEN_USER` that the call
    // fills, and `len` is a local.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some((&raw mut info).cast()),
            num::size_u32::<TokenUserAndSid>(),
            &raw mut len,
        )
    }
    .map_err(os_error)?;
    // SAFETY: the call succeeded, so the pointer refers to a valid SID inside `info`, which is still alive.
    unsafe { sid_string(info.user.User.Sid) }
}

/// A SID converted from text.
pub struct Sid(LocalMemory);

impl Sid {
    /// Converts `text`, such as "S-1-5-18". Anything but "S-1-", digits and dashes is refused, so `text` can't add
    /// other SDDL to a security descriptor that includes it.
    ///
    /// # Errors
    ///
    /// `InvalidInput` when `text` isn't a SID in the form above, and any error from Windows for converting it.
    pub fn parse(text: &str) -> io::Result<Sid> {
        if !text.starts_with("S-1-") || !text.bytes().skip(4).all(|b| b.is_ascii_digit() || b == b'-') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a user's SID"));
        }
        let text = wide(text);
        let mut sid = PSID::default();
        // SAFETY: `text` ends in a NUL and outlives the call, and `sid` is a local the call writes.
        unsafe { ConvertStringSidToSidW(PCWSTR(text.as_ptr()), &raw mut sid) }.map_err(os_error)?;
        Ok(Sid(LocalMemory(sid.0)))
    }

    /// Valid while `self` lives.
    pub fn as_psid(&self) -> PSID {
        PSID(self.0.0)
    }
}

/// Whether `text` is a SID that Windows accepts.
pub fn is_sid(text: &str) -> bool {
    Sid::parse(text).is_ok()
}

/// A security descriptor built from SDDL, to create an object with.
pub struct SecurityDescriptor(LocalMemory);

// SAFETY: the descriptor is memory this value alone owns, allocated by Windows and freed once when it drops.
unsafe impl Send for SecurityDescriptor {}
// SAFETY: nothing changes the descriptor once it is made: the calls it is passed to only read it.
unsafe impl Sync for SecurityDescriptor {}

impl SecurityDescriptor {
    /// A security descriptor made from `sddl`, as Windows converts it.
    ///
    /// # Errors
    ///
    /// Any error from Windows for `sddl`, such as one that isn't a security descriptor.
    pub fn from_sddl(sddl: &str) -> io::Result<Self> {
        let sddl = wide(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `sddl` ends in a NUL and outlives the call, and `sd` is a local the call writes.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &raw mut sd,
                None,
            )
        }
        .map_err(os_error)?;
        Ok(SecurityDescriptor(LocalMemory(sd.0)))
    }

    /// Valid while `self` lives.
    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: num::size_u32::<SECURITY_ATTRIBUTES>(),
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

/// The owner of a kernel object such as a pipe, as a string SID.
///
/// # Errors
///
/// Any error from Windows for the object's security information, or when its owner can't be written out.
pub fn owner_of(handle: HANDLE) -> io::Result<String> {
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle goes by value (one that is closed makes the call fail); `owner` and `sd` are locals the call
    // writes.
    let err = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            Some(&raw mut sd),
        )
    };
    if err != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(err.0.cast_signed()));
    }
    let _memory = LocalMemory(sd.0);
    // SAFETY: the call succeeded, so `owner` points to the owner's SID in `sd`. `_memory` frees `sd` after this.
    unsafe { sid_string(owner) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_it_runs_as() {
        let sid = current_user_sid().unwrap();
        assert!(sid.starts_with("S-1-5-"), "{sid}");
        assert!(is_sid(&sid));
        assert!(!is_sid("S-1-5-21)(A;;GA;;;WD"));
        assert!(!is_sid("WD"));
        assert!(!is_sid("S-1-"));
    }

    #[test]
    fn builds_security_descriptors() {
        assert!(SecurityDescriptor::from_sddl("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12019b;;;S-1-5-11)").is_ok());
        assert!(SecurityDescriptor::from_sddl("D:P(A;;GA;;;not-a-sid)").is_err());
    }
}
