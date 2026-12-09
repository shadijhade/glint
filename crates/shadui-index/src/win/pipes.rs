//! Named pipes.

#[cfg(test)]
use super::os_error;
use super::{Handle, wide};
#[cfg(test)]
use std::io;
use windows::Win32::System::Pipes::{PeekNamedPipe, WaitNamedPipeW};
use windows::core::PCWSTR;

/// Waits up to `limit_ms` for the pipe `name` to have a free instance. It reports no result, because the caller
/// opens the pipe again either way and that reports any error.
pub(crate) fn wait_for_pipe(name: &str, limit_ms: u32) {
    let name = wide(name);
    // SAFETY: `name` ends in a NUL and outlives the call.
    let _ = unsafe { WaitNamedPipeW(PCWSTR(name.as_ptr()), limit_ms) };
}

/// How many bytes wait to be read on `pipe`, which are left there.
///
/// # Errors
///
/// Any error from `PeekNamedPipe`, which fails once the other end is closed.
pub(crate) fn pipe_available(pipe: &Handle) -> windows::core::Result<u32> {
    let mut available = 0u32;
    // SAFETY: `pipe` is open as long as the reference lives, no bytes are read, and `available` is a local the call
    // writes.
    unsafe { PeekNamedPipe(pipe.raw(), None, 0, None, Some(&raw mut available), None) }?;
    Ok(available)
}

/// The only instance of a pipe that a test serves by hand, for synchronous I/O, with Windows' default security,
/// which lets the user who made it in.
#[cfg(test)]
pub(crate) struct TestPipe(Handle);

#[cfg(test)]
impl TestPipe {
    /// Creates the pipe `name`.
    ///
    /// # Errors
    ///
    /// When Windows can't create it, as when something serves `name` already.
    pub(crate) fn create(name: &str) -> io::Result<TestPipe> {
        use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
        use windows::Win32::System::Pipes::{
            CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        };
        // SAFETY: the name ends in a NUL, and the temporary that holds it lives until the call has returned; without
        // security attributes the pipe gets the default descriptor.
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide(name).as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                1 << 16,
                1 << 16,
                0,
                None,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `CreateNamedPipeW` just returned this handle, which nothing else owns or closes.
        Ok(TestPipe(unsafe { Handle::from_raw(handle) }))
    }

    /// Waits until a client has opened the pipe, then gives the instance to read and write.
    ///
    /// # Errors
    ///
    /// Any error from Windows for the connection, other than that the client is there already.
    pub(crate) fn accept(self) -> io::Result<Handle> {
        use windows::Win32::Foundation::ERROR_PIPE_CONNECTED;
        use windows::Win32::System::Pipes::ConnectNamedPipe;
        // SAFETY: the instance is open, and `create` made it without `FILE_FLAG_OVERLAPPED`, so with no `OVERLAPPED`
        // the call returns once a client is there.
        match unsafe { ConnectNamedPipe(self.0.raw(), None) } {
            Ok(()) => Ok(self.0),
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(self.0),
            Err(e) => Err(os_error(e)),
        }
    }
}
