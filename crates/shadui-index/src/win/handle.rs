//! An owned kernel handle.

use std::fs::File;
use std::os::windows::io::IntoRawHandle;
use windows::Win32::Foundation::{CloseHandle, HANDLE};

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
