//! Processes: whether this one runs as administrator, the program another runs, and waiting for another to end.

use crate::error::{CallError, Named};
use crate::sync::wait;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, HANDLE};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::core::PWSTR;

// At their old paths too, for callers outside this crate.
pub use crate::locale::user_languages;
pub use crate::system_information::windows_build;

/// Whether this process runs with an administrator's rights, as it does when elevated.
#[must_use]
pub fn is_admin() -> bool {
    // SAFETY: no arguments.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// The path of the program process `pid` runs. `None` when the process has ended or Windows won't say.
#[must_use]
pub fn image_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: no pointers. The handle it gives is owned below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    // SAFETY: a handle just opened, which nothing else owns or closes.
    let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let mut path = [0u16; 1024];
    let mut size = u32::try_from(path.len()).unwrap_or(u32::MAX);
    // SAFETY: the handle is open until `process` is dropped, after the call; `path` has the `size` units the call is
    // told of.
    unsafe {
        QueryFullProcessImageNameW(
            HANDLE(process.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &raw mut size,
        )
    }
    .ok()?;
    let path = path.get(..size as usize)?;
    (!path.is_empty()).then(|| PathBuf::from(OsString::from_wide(path)))
}

/// Why a process couldn't be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// No process has that id: it has ended, or never ran.
    #[error("there is no such process")]
    NoSuchProcess,
    #[error(transparent)]
    Call(#[from] CallError),
}

/// A process to wait for, held open until dropped.
#[derive(Debug)]
pub struct Process(OwnedHandle);

impl Process {
    /// Opens process `pid` to wait for it to end, and for nothing else.
    ///
    /// # Errors
    ///
    /// [`OpenError::NoSuchProcess`] when no process has that id, and [`OpenError::Call`] when Windows won't open it.
    pub fn open_to_wait(pid: u32) -> Result<Self, OpenError> {
        // SAFETY: no pointers. The handle it gives is owned below.
        let opened = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) };
        if opened
            .as_ref()
            .is_err_and(|error| error.code() == ERROR_INVALID_PARAMETER.to_hresult())
        {
            return Err(OpenError::NoSuchProcess);
        }
        let handle = opened.named("OpenProcess")?;
        // SAFETY: a handle just opened, which nothing else owns or closes.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle.0) }))
    }

    /// Waits up to `timeout` for the process to end: whether it has.
    ///
    /// # Errors
    ///
    /// When Windows can't wait on the process.
    pub fn wait(&self, timeout: Duration) -> Result<bool, CallError> {
        wait(self.0.as_handle(), timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_process_is_waited_for_until_it_ends() {
        let mut child = Command::new("cmd")
            .args(["/c", "ping -n 2 127.0.0.1 >nul"])
            .stdout(Stdio::null())
            .spawn()
            .expect("cmd starts");
        let process = Process::open_to_wait(child.id()).expect("a child can be waited for");
        assert_eq!(process.wait(Duration::ZERO).ok(), Some(false), "it is still running");
        assert_eq!(
            process.wait(Duration::from_secs(30)).ok(),
            Some(true),
            "and then it ends"
        );
        let _ = child.wait();
    }

    #[test]
    fn a_process_program_is_read_by_its_id() {
        let program = std::env::current_exe().expect("this program's path");
        let found = image_path(std::process::id()).expect("this process's program");
        assert_eq!(found.file_name(), program.file_name());
        // Process ids are multiples of 4, so this one is never in use.
        assert_eq!(image_path(0x7FFF_FFFE), None);
    }

    #[test]
    fn an_id_without_a_process_is_no_such_process() {
        // Process ids are multiples of 4, so this one is never in use.
        assert!(matches!(
            Process::open_to_wait(0x7FFF_FFFE),
            Err(OpenError::NoSuchProcess)
        ));
    }
}
