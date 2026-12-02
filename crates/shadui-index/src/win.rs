//! Small safe wrappers over the Win32 calls the service, the installer and the client share.

use crate::num;
use std::borrow::Borrow;
use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::ops::{Deref, DerefMut};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::IntoRawHandle;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, MAX_PATH};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SE_PRIVILEGE_ENABLED, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_ACCESS_MASK,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    FILE_INFO_BY_HANDLE_CLASS, GetDriveTypeW, GetFileInformationByHandleEx, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_ROUTINE_FLAGS, REG_SZ,
    REG_VALUE_TYPE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegGetValueW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, OpenProcessToken, SetThreadInformation,
    THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
    ThreadPowerThrottling,
};
use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{GUID, PCWSTR, PWSTR};

/// Asks Windows to run the calling thread at high quality of service, as it runs a focused app's. A
/// service's threads are utility ones otherwise, which Windows keeps to a hybrid processor's efficient
/// cores: on a Core Ultra 7 265K (8 performance cores, 12 efficient ones) the plain pass of a search
/// over C:'s 3.3 million names took 9 ms there, where every core takes it in 4. For the threads that
/// answer the app and the pool they search with (which also reads a drive's records when the whole
/// drive is read); the threads that follow the change journal stay as Windows has them. Windows before
/// 10 version 1709 has no such thing and says no, which changes nothing.
pub fn high_qos() {
    // Execution speed is what's asked about, and it's not to be throttled.
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    let size = num::size_u32::<THREAD_POWER_THROTTLING_STATE>();
    // SAFETY: the thread's own pseudo-handle, and `state` a local passed with its own size.
    let _ = unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw const state).cast(),
            size,
        )
    };
}

/// A NUL-terminated UTF-16 copy of `text`.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// A windows-rs error as an `io::Error`, keeping the Win32 code when there is one.
pub fn os_error(e: impl Borrow<windows::core::Error>) -> io::Error {
    let e = e.borrow();
    let code = e.code().0.cast_unsigned();
    if code & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((code & 0xFFFF).cast_signed())
    } else {
        io::Error::other(e.message())
    }
}

/// An owned kernel handle, closed when dropped.
pub struct Handle(pub HANDLE);

// SAFETY: a kernel handle is a number that is good on every thread of the process; all this value does to it on
// its own is close it, once, when it drops.
unsafe impl Send for Handle {}
// SAFETY: what threads do to the object through a shared handle (signal an event, read a pipe), Windows itself
// keeps in order.
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: the handle belongs to this value alone and isn't the invalid one (checked): it is closed once,
            // here.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

impl From<File> for Handle {
    fn from(file: File) -> Self {
        Handle(HANDLE(file.into_raw_handle()))
    }
}

/// A zeroed buffer aligned to 4096 bytes. Unbuffered reads and the structures Windows fills need an aligned one.
pub struct AlignedBuf {
    /// 4095 bytes longer than the buffer, which starts at the first aligned byte.
    memory: Vec<u8>,
    start: usize,
    len: usize,
}

impl AlignedBuf {
    const ALIGN: usize = 4096;

    pub fn new(len: usize) -> Self {
        let memory = vec![0; len + Self::ALIGN - 1];
        let start = memory.as_ptr().align_offset(Self::ALIGN);
        AlignedBuf { memory, start, len }
    }
}

impl Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.memory[self.start..self.start + self.len]
    }
}

impl DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.memory[self.start..self.start + self.len]
    }
}

/// Fills `buf` with the information that `class` names about an open file.
///
/// # Errors
///
/// Any error from Windows for `class` on `file`.
pub fn file_information(
    file: &Handle,
    class: FILE_INFO_BY_HANDLE_CLASS,
    buf: &mut AlignedBuf,
) -> windows::core::Result<()> {
    // SAFETY: `file` is open, and `buf` is passed with its length. It is aligned for every class.
    unsafe {
        GetFileInformationByHandleEx(
            file.0,
            class,
            buf.as_mut_ptr().cast(),
            u32::try_from(buf.len()).unwrap_or(u32::MAX),
        )
    }
}

/// What `GetDriveTypeW` returns for a fixed drive and for a network drive.
pub const DRIVE_FIXED: u32 = 3;
pub const DRIVE_REMOTE: u32 = 4;

/// The type of the drive whose root folder is `root`, such as `C:\`.
pub fn drive_type(root: &str) -> u32 {
    let root = wide(root);
    // SAFETY: `root` ends in a NUL and outlives the call.
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }
}

/// The letters of the fixed drives.
pub fn fixed_drives() -> impl Iterator<Item = char> {
    // SAFETY: the call takes nothing and returns a bit mask.
    let letters = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(move |(i, _)| letters & (1 << i) != 0)
        .map(|(_, letter)| letter)
        .filter(|letter| drive_type(&format!(r"{letter}:\")) == DRIVE_FIXED)
}

/// The serial number and file system ("NTFS") of the volume whose root folder is `root`.
///
/// # Errors
///
/// Any error from Windows for the volume `root`.
pub fn volume_information(root: &str) -> io::Result<(u32, String)> {
    let root = wide(root);
    let mut serial = 0;
    let mut name = [0u16; MAX_PATH as usize + 1];
    // SAFETY: `root` ends in a NUL and outlives the call. `serial` is a local, and `name` is passed with its length.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            None,
            Some(&raw mut serial),
            None,
            None,
            Some(&mut name),
        )
    }
    .map_err(os_error)?;
    let name = name.split(|&unit| unit == 0).next().unwrap_or_default();
    Ok((serial, String::from_utf16_lossy(name)))
}

/// Memory that Windows allocated with `LocalAlloc`, freed when dropped.
pub struct LocalMemory(*mut c_void);

impl LocalMemory {
    /// # Safety
    /// `memory` must be null or allocated with `LocalAlloc`, and nothing else may free it.
    pub unsafe fn new(memory: *mut c_void) -> Self {
        LocalMemory(memory)
    }
}

impl Drop for LocalMemory {
    fn drop(&mut self) {
        // SAFETY: the memory is null, which is ignored, or allocated with `LocalAlloc` and only freed here.
        unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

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

/// The path of the known folder `id`.
///
/// # Errors
///
/// Any error from Windows for the folder, such as an `id` it doesn't know, and one when its path isn't readable.
pub fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    // SAFETY: `id` is a live reference, and no token is passed.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.map_err(os_error)?;
    // SAFETY: on success the path is a NUL-terminated string Windows allocated, not freed yet.
    let result = unsafe { path.to_string() }
        .map(PathBuf::from)
        .map_err(|_| io::Error::other("unreadable folder path"));
    // SAFETY: the path is the string `SHGetKnownFolderPath` allocated; it was copied above and is freed once, with
    // `CoTaskMemFree`, as the call documents.
    unsafe { CoTaskMemFree(Some(path.0 as *const _)) };
    result
}

/// An open HKLM key, closed when dropped.
pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key is the one `create` opened for this value alone, closed once.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// A registry status as a result.
///
/// # Errors
///
/// A `WIN32_ERROR` other than success, as its OS error.
fn reg(result: windows::Win32::Foundation::WIN32_ERROR) -> io::Result<()> {
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result.0.cast_signed()))
    }
}

impl Key {
    /// Opens (creating if needed) `HKLM\{path}`.
    ///
    /// # Errors
    ///
    /// Any error from Windows for creating or opening the key.
    pub fn create(path: &str, write: bool) -> io::Result<Key> {
        let mut key = HKEY::default();
        let access = if write { KEY_READ | KEY_WRITE } else { KEY_READ };
        // SAFETY: the path ends in a NUL, and the temporary that holds it lives until the call has returned; `key` is a
        // local the call writes.
        reg(unsafe {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(wide(path).as_ptr()),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                access,
                None,
                &raw mut key,
                None,
            )
        })?;
        Ok(Key(key))
    }

    /// Reads a value of one of the types in `types`.
    ///
    /// # Errors
    ///
    /// `NotFound` when the key has no such value, and any other error from reading it.
    fn get(&self, name: &str, types: REG_ROUTINE_FLAGS) -> io::Result<Vec<u16>> {
        let name = wide(name);
        let read = |buf: Option<&mut [u16]>| {
            let mut len = buf
                .as_deref()
                .map_or(0, |buf| u32::try_from(size_of_val(buf)).unwrap_or(u32::MAX));
            let buf = buf.map(|buf| buf.as_mut_ptr().cast());
            // SAFETY: the key is open as long as `self`, and `name` ends in a NUL and outlives the call. `len` is the
            // buffer's size in bytes. Without a buffer, the call only writes the value's size to `len`.
            reg(unsafe {
                RegGetValueW(
                    self.0,
                    None,
                    PCWSTR(name.as_ptr()),
                    types,
                    None,
                    buf,
                    Some(&raw mut len),
                )
            })
            .map(|()| len as usize)
        };
        let mut buf = vec![0u16; read(None)?.div_ceil(2)];
        let len = read(Some(&mut buf))?;
        buf.truncate(len / 2);
        Ok(buf)
    }

    /// Writes a value of the type `kind`.
    ///
    /// # Errors
    ///
    /// Any error from Windows for writing the value.
    fn set(&self, name: &str, kind: REG_VALUE_TYPE, value: &[u16]) -> io::Result<()> {
        let name = wide(name);
        let value: Vec<u8> = value.iter().flat_map(|u| u.to_le_bytes()).collect();
        // SAFETY: the key is open as long as `self`, and `name` ends in a NUL and outlives the call.
        reg(unsafe { RegSetValueExW(self.0, PCWSTR(name.as_ptr()), None, kind, Some(&value)) })
    }

    /// A `REG_SZ` or `REG_EXPAND_SZ` value (expanded).
    ///
    /// # Errors
    ///
    /// As `get`: `NotFound` when the key has no such value, and any other error from reading it.
    pub fn string(&self, name: &str) -> io::Result<String> {
        let buf = self.get(name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)?;
        // Windows expands a value in place, which can leave characters of the original after the NUL.
        let text = buf.split(|&unit| unit == 0).next().unwrap_or_default();
        Ok(String::from_utf16_lossy(text))
    }

    /// A `REG_MULTI_SZ` value's strings.
    ///
    /// # Errors
    ///
    /// As `string`.
    pub fn strings(&self, name: &str) -> io::Result<Vec<String>> {
        let buf = self.get(name, RRF_RT_REG_MULTI_SZ)?;
        Ok(buf
            .split(|&u| u == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect())
    }

    /// Sets a `REG_SZ` value.
    ///
    /// # Errors
    ///
    /// Any error from writing the value.
    pub fn set_string(&self, name: &str, value: &str) -> io::Result<()> {
        self.set(name, REG_SZ, &wide(value))
    }

    /// Deletes a value; one that isn't there is fine. True if there was one.
    ///
    /// # Errors
    ///
    /// Any error from deleting the value other than that there is none.
    pub fn delete(&self, name: &str) -> io::Result<bool> {
        // SAFETY: the key is open as long as `self`; the name ends in a NUL, and the temporary that holds it lives
        // until the call has returned.
        match reg(unsafe { RegDeleteValueW(self.0, PCWSTR(wide(name).as_ptr())) }) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Sets a `REG_MULTI_SZ` value.
    ///
    /// # Errors
    ///
    /// Any error from writing the value.
    pub fn set_strings(&self, name: &str, values: &[String]) -> io::Result<()> {
        // Each string ends in a NUL, and one more ends the list.
        let mut list: Vec<u16> = values.iter().flat_map(wide).collect();
        list.push(0);
        self.set(name, REG_MULTI_SZ, &list)
    }
}

/// Where the service keeps its snapshots and log: LocalSystem's own local app data, which only
/// SYSTEM and administrators can open (the snapshots list every file name on the drives).
///
/// # Errors
///
/// When LocalSystem's profile list can't be read.
pub fn data_dir() -> io::Result<PathBuf> {
    let profiles = Key::create(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\S-1-5-18",
        false,
    )?;
    Ok(PathBuf::from(profiles.string("ProfileImagePath")?)
        .join("AppData")
        .join("Local")
        .join("ShadUI Ripgrep")
        .join("Index"))
}

/// From the registry: `GetVersionEx` answers for compatibility, and `ProductName` still says
/// "Windows 10" on Windows 11.
pub fn windows_version() -> String {
    let Ok(key) = Key::create(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", false) else {
        return "Windows".into();
    };
    let get = |name: &str| key.string(name).unwrap_or_default();
    let build = get("CurrentBuild");
    let release = if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        "11"
    } else {
        "10"
    };
    let product = get("ProductName");
    let edition = product
        .trim_start_matches("Windows 10 ")
        .trim_start_matches("Windows 11 ");
    format!("Windows {release} {edition} {} (build {build})", get("DisplayVersion"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_PROCESS_APPKEY, RegLoadAppKeyW};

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

    #[test]
    fn buffers_are_aligned_and_zeroed() {
        for len in [0, 1, 4096, 10_000, 8 << 20] {
            let mut buf = AlignedBuf::new(len);
            assert!(buf.as_ptr().addr().is_multiple_of(4096));
            assert!(buf.len() == len && buf.iter().all(|&b| b == 0));
            buf.fill(1);
            assert!(buf.iter().all(|&b| b == 1));
        }
    }

    #[test]
    fn writes_and_reads_registry_values() {
        // A hive loaded from a file, so nothing is written to this PC's registry.
        let dir = std::env::temp_dir().join(format!("shadui-index-registry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = wide(dir.join("hive"));
        let mut hive = HKEY::default();
        // SAFETY: `file` ends in a NUL and outlives the call, and `hive` is a local.
        reg(unsafe {
            RegLoadAppKeyW(
                PCWSTR(file.as_ptr()),
                &raw mut hive,
                (KEY_READ | KEY_WRITE).0,
                REG_PROCESS_APPKEY,
                None,
            )
        })
        .unwrap();
        let key = Key(hive);
        assert_eq!(key.string("Package").unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!key.delete("Package").unwrap());
        for text in ["Glint.Tést_4cqh9yg7jc6m4", ""] {
            key.set_string("Package", text).unwrap();
            assert_eq!(key.string("Package").unwrap(), text);
        }
        for users in [
            vec![],
            vec!["S-1-5-18".to_string()],
            vec!["S-1-5-18".into(), "S-1-5-19".into()],
        ] {
            key.set_strings("Users", &users).unwrap();
            assert_eq!(key.strings("Users").unwrap(), users);
        }
        assert!(
            key.string("Users").is_err() && key.strings("Package").is_err(),
            "the wrong type"
        );
        key.set("Profile", REG_EXPAND_SZ, &wide(r"%SystemRoot%\config"))
            .unwrap();
        let expanded = format!(r"{}\config", std::env::var("SystemRoot").unwrap());
        assert_eq!(key.string("Profile").unwrap(), expanded);
        assert!(key.delete("Package").unwrap());
        assert!(key.string("Package").is_err());
        drop(key);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_the_system_profile() {
        let dir = data_dir().unwrap();
        assert!(
            dir.to_string_lossy()
                .to_lowercase()
                .contains(r"system32\config\systemprofile"),
            "{}",
            dir.display()
        );
    }
}
