//! Waiting on a kernel object, such as a process or a change notification.

use crate::error::CallError;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};

/// Waits up to `timeout` for `handle` to be signaled: whether it was. A timeout longer than Windows counts (about 49
/// days) waits for good.
///
/// # Errors
///
/// When the handle can't be waited on.
pub(crate) fn wait(handle: BorrowedHandle<'_>, timeout: Duration) -> Result<bool, CallError> {
    let milliseconds = u32::try_from(timeout.as_millis()).unwrap_or(INFINITE);
    // SAFETY: the handle is open while it is borrowed; the timeout is a number.
    let woke = unsafe { WaitForSingleObject(HANDLE(handle.as_raw_handle()), milliseconds) };
    match woke {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(CallError::last("WaitForSingleObject")),
    }
}
