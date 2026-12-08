//! Processes: whether this one runs as administrator, the Windows build it runs on, and waiting for another to end.

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use crate::sync::wait;
use std::os::windows::io::{AsHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::ERROR_INVALID_PARAMETER;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::IsUserAnAdmin;

/// Whether this process runs with an administrator's rights, as it does when elevated.
#[must_use]
pub fn is_admin() -> bool {
    // SAFETY: no arguments.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// The build number of the Windows this process runs on, whatever compatibility mode the process is in.
///
/// # Errors
///
/// When Windows can't say.
pub fn windows_build() -> Result<u32, CallError> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_u32::<OSVERSIONINFOW>(),
        ..Default::default()
    };
    // SAFETY: `info` is a local OSVERSIONINFOW with its size set, as RtlGetVersion requires, which the call writes.
    unsafe { RtlGetVersion(&raw mut info) }.ok().named("RtlGetVersion")?;
    Ok(info.dwBuildNumber)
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
    fn the_build_is_one_of_windows_10_or_later() {
        // 10240 is the first build of Windows 10.
        assert!(windows_build().is_ok_and(|build| build >= 10240));
    }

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
    fn an_id_without_a_process_is_no_such_process() {
        // Process ids are multiples of 4, so this one is never in use.
        assert!(matches!(
            Process::open_to_wait(0x7FFF_FFFE),
            Err(OpenError::NoSuchProcess)
        ));
    }
}
