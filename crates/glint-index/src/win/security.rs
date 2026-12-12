//! Tokens, SIDs and security descriptors.

use super::{Handle, LocalMemory, os_error, wide};
use crate::num;
use std::io;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_NOT_ALL_ASSIGNED, ERROR_SUCCESS, GetLastError, HANDLE};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, GetSecurityInfo, NO_MULTIPLE_TRUSTEE, SDDL_REVISION_1,
    SE_FILE_OBJECT, SE_KERNEL_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER,
    TRUSTEE_W,
};
use windows::Win32::Security::{
    ACL, AdjustTokenPrivileges, DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, GetTokenInformation,
    LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SE_DACL_PROTECTED, SE_PRIVILEGE_ENABLED, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_ACCESS_MASK, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES,
    TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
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
    // SAFETY: `OpenProcessToken` just opened this handle, which nothing else owns or closes.
    Ok(unsafe { Handle::from_raw(token) })
}

/// Enables a privilege of this process by name, such as "`SeBackupPrivilege`". It can only enable one the process
/// already has.
///
/// # Errors
///
/// When the process's token can't be opened, `name` isn't a privilege Windows knows, the token can't be adjusted,
/// or the process doesn't hold the privilege (`ERROR_NOT_ALL_ASSIGNED`).
pub(crate) fn enable_privilege(name: &str) -> io::Result<()> {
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
    unsafe { AdjustTokenPrivileges(token.raw(), false, Some(&raw const privileges), 0, None, None) }
        .map_err(os_error)?;
    // It succeeds without enabling a privilege the token doesn't hold, and says so only in the last error, which
    // nothing has changed since.
    // SAFETY: `GetLastError` only reads this thread's last error.
    if unsafe { GetLastError() } == ERROR_NOT_ALL_ASSIGNED {
        return Err(io::Error::from_raw_os_error(ERROR_NOT_ALL_ASSIGNED.0.cast_signed()));
    }
    Ok(())
}

/// Whether this process runs with an administrator's full token (after the UAC prompt).
pub(crate) fn is_elevated() -> bool {
    let Ok(token) = process_token(TOKEN_QUERY) else {
        return false;
    };
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0;
    // SAFETY: `token` is open; `elevation` is a local of the size passed, the structure `TokenElevation` fills, and
    // `len` a local.
    let ok = unsafe {
        GetTokenInformation(
            token.raw(),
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
pub(crate) fn current_user_sid() -> io::Result<String> {
    user_sid(&process_token(TOKEN_QUERY)?)
}

/// The SID of the user signed in to this PC's interactive session, read from the token of the shell
/// (the taskbar) that session runs. The helper that asks for administrator approval grants only to
/// that user, whatever account approves the prompt.
///
/// # Errors
///
/// When the shell's window or process can't be found, or its token can't be opened or read.
pub(crate) fn interactive_user_sid() -> io::Result<String> {
    let class = wide("Shell_TrayWnd");
    // SAFETY: the class name ends in a NUL and outlives the call, and no parent or child window is given.
    let window = unsafe { FindWindowExW(None, None, PCWSTR(class.as_ptr()), PCWSTR::null()) }.map_err(os_error)?;
    let mut pid = 0u32;
    // SAFETY: `window` is a window handle Windows just returned, and `pid` is a local the call writes.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
    // SAFETY: the call takes no pointers; a process that is gone makes it fail.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.map_err(os_error)?;
    // SAFETY: `OpenProcess` just returned this handle, which nothing else owns or closes.
    let process = unsafe { Handle::from_raw(process) };
    let mut token = HANDLE::default();
    // SAFETY: `process` is open, and `token` is a local the call writes.
    unsafe { OpenProcessToken(process.raw(), TOKEN_QUERY, &raw mut token) }.map_err(os_error)?;
    // SAFETY: `OpenProcessToken` just returned this handle, which nothing else owns or closes.
    let token = unsafe { Handle::from_raw(token) };
    user_sid(&token)
}

/// The user of the open `token`, e.g. "S-1-5-21-…-1001".
///
/// # Errors
///
/// When the token's user can't be read or written out as text.
fn user_sid(token: &Handle) -> io::Result<String> {
    let mut info = TokenUserAndSid {
        user: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    let mut len = 0;
    // SAFETY: `token` is open. `info` is a local of the size passed and starts with the `TOKEN_USER` that the call
    // fills, and `len` is a local.
    unsafe {
        GetTokenInformation(
            token.raw(),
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
pub(crate) struct Sid(LocalMemory);

impl Sid {
    /// Converts `text`, such as "S-1-5-18". Anything but "S-1-", digits and dashes is refused, so `text` can't add
    /// other SDDL to a security descriptor that includes it.
    ///
    /// # Errors
    ///
    /// `InvalidInput` when `text` isn't a SID in the form above, and any error from Windows for converting it.
    pub(crate) fn parse(text: &str) -> io::Result<Sid> {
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
    pub(crate) fn as_psid(&self) -> PSID {
        PSID(self.0.0)
    }
}

/// Whether `text` is a SID that Windows accepts.
pub(crate) fn is_sid(text: &str) -> bool {
    Sid::parse(text).is_ok()
}

/// Adds an entry to the access list of the folder at `path` that grants `user` the rights in `access`, which its
/// subfolders and files inherit. The rest of the list stays as it is, including whether the folder inherits its
/// parent's entries. A folder with no list at all (a NULL DACL, which lets everyone in) keeps it. It already
/// grants `user` that access, and a list set in its place would name only the new entry and take access from
/// everyone else.
///
/// # Errors
///
/// Any error from Windows for reading or changing the folder's access list, such as `ERROR_ACCESS_DENIED` when
/// the caller may not change it.
pub(crate) fn grant_inherited_access(path: &Path, user: &Sid, access: u32) -> io::Result<()> {
    let name = wide(path);
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `name` ends in a NUL and outlives the call, and `dacl` and `sd` are locals the call writes.
    unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&raw mut dacl),
            None,
            &raw mut sd,
        )
    }
    .ok()
    .map_err(os_error)?;
    // Windows allocated the descriptor with `LocalAlloc`. `dacl` points into it, so it is freed after the last use
    // of `dacl`, when this function returns.
    let _sd = LocalMemory(sd.0);
    if dacl.is_null() {
        return Ok(());
    }
    let (mut control, mut revision) = (0u16, 0u32);
    // SAFETY: `sd` is the descriptor Windows just returned, alive in `_sd`, and `control` and `revision` are locals.
    unsafe { GetSecurityDescriptorControl(sd, &raw mut control, &raw mut revision) }.map_err(os_error)?;
    // Keep the existing setting. A folder that doesn't inherit its parent's permissions must not start to.
    let inheritance = if control & SE_DACL_PROTECTED.0 != 0 {
        PROTECTED_DACL_SECURITY_INFORMATION
    } else {
        UNPROTECTED_DACL_SECURITY_INFORMATION
    };
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: access,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_USER,
            ptstrName: PWSTR(user.as_psid().0.cast()),
        },
    };
    let mut granted: *mut ACL = std::ptr::null_mut();
    // SAFETY: the trustee's name is the SID, as `TRUSTEE_IS_SID` says, and `user` outlives the call. `dacl` points into
    // the descriptor that `_sd` keeps alive, and `granted` is a local the call writes.
    unsafe { SetEntriesInAclW(Some(&[entry]), Some(dacl), &raw mut granted) }
        .ok()
        .map_err(os_error)?;
    // Allocated with `LocalAlloc` as well.
    let _granted = LocalMemory(granted.cast());
    // Windows passes the new entry on to everything inside that inherits its folder's permissions.
    // SAFETY: `name` ends in a NUL and outlives the call, and `granted` is the list `SetEntriesInAclW` made, alive in
    // `_granted`.
    unsafe {
        SetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | inheritance,
            None,
            None,
            Some(granted),
            None,
        )
    }
    .ok()
    .map_err(os_error)
}

/// A security descriptor built from SDDL, to create an object with.
pub(crate) struct SecurityDescriptor(LocalMemory);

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
    pub(crate) fn from_sddl(sddl: &str) -> io::Result<Self> {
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
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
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
pub(crate) fn owner_of(handle: HANDLE) -> io::Result<String> {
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

    /// Every process holds the right to pass through folders, and only the system holds the right to act as part of
    /// the operating system.
    #[test]
    fn enables_only_a_privilege_the_process_holds() {
        enable_privilege("SeChangeNotifyPrivilege").unwrap();
        let not_held = enable_privilege("SeTcbPrivilege").unwrap_err();
        assert_eq!(
            not_held.raw_os_error(),
            Some(ERROR_NOT_ALL_ASSIGNED.0.cast_signed()),
            "{not_held}"
        );
        assert!(enable_privilege("SeNoSuchPrivilege").is_err());
    }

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

    /// Whether `path`'s DACL is NULL, which Windows reads as everybody having full control.
    fn null_dacl(path: &Path) -> bool {
        let name = wide(path);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `name` ends in a NUL and outlives the call, and `dacl` and `sd` are locals the call writes.
        let err = unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(name.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&raw mut dacl),
                None,
                &raw mut sd,
            )
        };
        assert_eq!(err, ERROR_SUCCESS, "reading the DACL of {}", path.display());
        let null = dacl.is_null();
        let _sd = LocalMemory(sd.0);
        null
    }

    /// A folder that removes itself when it goes out of scope, whatever an assertion does.
    struct TempFolder(std::path::PathBuf);

    impl Drop for TempFolder {
        fn drop(&mut self) {
            crate::remove_test_files(&self.0);
        }
    }

    /// A folder left open on purpose has a NULL DACL, which lets everybody in. Adding an entry must not narrow it.
    #[test]
    fn grant_keeps_a_null_dacl() {
        let dir = TempFolder(std::env::temp_dir().join(format!("glint-null-dacl-{}", std::process::id())));
        crate::remove_test_files(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();
        let name = wide(&dir.0);
        // SAFETY: `name` ends in a NUL and outlives the call; a NULL DACL is what is being set.
        let set = unsafe {
            SetNamedSecurityInfoW(
                PCWSTR(name.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
            )
        };
        assert_eq!(set, ERROR_SUCCESS);
        assert!(null_dacl(&dir.0), "the folder starts with a NULL DACL");
        let me = Sid::parse(&current_user_sid().unwrap()).unwrap();
        let granted = grant_inherited_access(&dir.0, &me, 0x0012_0089);
        let kept = null_dacl(&dir.0);
        granted.unwrap();
        assert!(kept, "a NULL DACL still lets everybody in, including the new entry");
    }
}
