//! Small safe wrappers over the Win32 calls the service, the installer and the client share, in modules by
//! Windows area.

mod backup;
mod files;
mod pipes;
mod process;
mod registry;
mod security;
mod services;
mod shadow;
mod shell;
mod volumes;

pub(crate) use backup::BackupReader;
#[cfg(test)]
pub(crate) use files::Oplock;
pub(crate) use files::{
    ByReference, DRIVE_REMOTE, drive_type, file_attributes, file_information, fixed_drives, local_file_time,
    open_by_id, open_by_reference, open_in, volume_information, volume_mount_paths, volume_names,
};
#[cfg(test)]
pub(crate) use pipes::TestPipe;
pub(crate) use pipes::{pipe_available, wait_for_pipe};
pub(crate) use process::{cancel_synchronous_io, high_qos, on_console_control, open_current_thread};
#[cfg(test)]
pub(crate) use process::{process_cpu_time, set_process_affinity, set_process_eco};
pub(crate) use registry::{Key, data_dir, windows_version};
pub(crate) use security::{
    SecurityDescriptor, Sid, current_user_sid, enable_privilege, grant_inherited_access, is_elevated, is_sid, owner_of,
};
pub(crate) use services::service_exists;
pub(crate) use shadow::{Vss, object_directory};
pub(crate) use shell::{ElevateError, known_folder, run_elevated};
pub(crate) use volumes::{
    cancel_io, create_usn_journal, ntfs_file_record, ntfs_volume_data, query_usn_journal, read_at, read_file_usn_data,
    read_usn_journal,
};

use std::borrow::Borrow;
use std::ffi::{OsStr, c_void};
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{FromRawHandle, IntoRawHandle};
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;

/// A NUL-terminated UTF-16 copy of `text`.
pub(crate) fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// A windows-rs error as an `io::Error`. A Win32 code stays the OS error it is. Any other error, such as an
/// NTSTATUS, reads as its message and keeps the windows-rs error as its source.
pub(crate) fn os_error(e: impl Borrow<windows::core::Error>) -> io::Error {
    let e = e.borrow();
    let code = e.code().0.cast_unsigned();
    if code & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((code & 0xFFFF).cast_signed())
    } else {
        io::Error::other(WindowsError(e.clone()))
    }
}

/// A windows-rs error with no Win32 code, shown as its message, with the error itself as its source.
#[derive(Debug, thiserror::Error)]
#[error("{}", .0.message())]
struct WindowsError(#[source] windows::core::Error);

/// An owned kernel handle, closed when dropped.
#[derive(Debug)]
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
            // A close that fails leaves nothing to undo, and a drop has nowhere to report it.
            // SAFETY: the handle belongs to this value alone and isn't the invalid one, as checked, so it is closed
            // once, here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

impl From<File> for Handle {
    fn from(file: File) -> Self {
        Handle(HANDLE(file.into_raw_handle()))
    }
}

/// A handle opened for synchronous I/O: a read or a control call on it is over when the call returns, so Windows
/// writes nothing to the caller's buffers after that. Only this module and its children make one, each from a handle
/// they opened without `FILE_FLAG_OVERLAPPED`.
#[derive(Debug)]
pub struct SyncHandle(Handle);

impl SyncHandle {
    /// Opens `path`, a file or a whole volume (`\\.\C:`), with `access` and `flags`, shared with every other program.
    /// `FILE_FLAG_OVERLAPPED` is left out of `flags`, which keeps the handle synchronous.
    ///
    /// # Errors
    ///
    /// Any error from opening `path`, such as `PermissionDenied` for a volume when the caller isn't an administrator.
    pub fn open(path: impl AsRef<Path>, access: u32, flags: u32) -> io::Result<SyncHandle> {
        OpenOptions::new()
            .access_mode(access)
            .custom_flags(flags & !FILE_FLAG_OVERLAPPED.0)
            .open(path)
            .map(|file| SyncHandle(Handle::from(file)))
    }

    /// What the file system says about the file, as `File::metadata` reads it.
    ///
    /// # Errors
    ///
    /// Any error from reading the file's information.
    pub fn metadata(&self) -> io::Result<Metadata> {
        // SAFETY: the `File` is made from this value's open handle and is never dropped, so the handle stays this
        // value's to close.
        let file = ManuallyDrop::new(unsafe { File::from_raw_handle(self.0.0.0) });
        file.metadata()
    }
}

impl Deref for SyncHandle {
    type Target = Handle;
    fn deref(&self) -> &Handle {
        &self.0
    }
}

impl From<SyncHandle> for Handle {
    fn from(handle: SyncHandle) -> Handle {
        handle.0
    }
}

/// A zeroed buffer aligned to 4096 bytes. Unbuffered reads and the structures Windows fills need an aligned one.
pub(crate) struct AlignedBuf {
    /// 4095 bytes longer than the buffer, which starts at the first aligned byte.
    memory: Vec<u8>,
    start: usize,
    len: usize,
}

impl AlignedBuf {
    const ALIGN: usize = 4096;

    pub(crate) fn new(len: usize) -> Self {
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

/// Memory that Windows allocated with `LocalAlloc`, freed when dropped. Only this module and its children make
/// one, each from memory that a call has just returned.
struct LocalMemory(*mut c_void);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        // SAFETY: the memory is null, which is ignored, or allocated with `LocalAlloc` and only freed here.
        unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_with_no_win32_code_reads_as_its_message_and_keeps_the_error_as_its_source() {
        use std::error::Error as _;
        use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, STATUS_OBJECT_NAME_NOT_FOUND};
        let status = windows::core::Error::from(STATUS_OBJECT_NAME_NOT_FOUND);
        let error = os_error(&status);
        assert_eq!(error.to_string(), status.message());
        let source = error
            .source()
            .and_then(|source| source.downcast_ref::<windows::core::Error>());
        assert_eq!(source.map(windows::core::Error::code), Some(status.code()));
        // A Win32 code stays the OS error it is.
        let denied = windows::core::Error::from(ERROR_ACCESS_DENIED.to_hresult());
        assert_eq!(os_error(denied).raw_os_error(), Some(5));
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
}
