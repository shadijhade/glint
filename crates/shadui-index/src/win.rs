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

pub use backup::BackupReader;
pub use files::{
    ByReference, DRIVE_REMOTE, drive_type, file_attributes, file_information, fixed_drives, local_file_time,
    open_by_id, open_by_reference, open_in, volume_information, volume_mount_paths, volume_names,
};
#[cfg(test)]
pub use pipes::TestPipe;
pub use pipes::wait_for_pipe;
pub use process::{cancel_synchronous_io, high_qos, on_console_control, open_current_thread};
pub use registry::{Key, data_dir, windows_version};
pub use security::{
    SecurityDescriptor, Sid, current_user_sid, enable_privilege, grant_inherited_access, is_elevated, is_sid, owner_of,
};
pub use services::service_exists;
pub use shadow::{Vss, object_directory};
pub use shell::{ElevateError, known_folder, run_elevated};

use std::borrow::Borrow;
use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::ops::{Deref, DerefMut};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::IntoRawHandle;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};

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
