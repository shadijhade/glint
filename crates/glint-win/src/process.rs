//! Processes: whether this one runs as administrator, the Windows build and display languages it runs with, and
//! waiting for another to end.

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use crate::sync::wait;
use std::os::windows::io::{AsHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::ERROR_INVALID_PARAMETER;
use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::core::PWSTR;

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

/// The display languages of the user this process runs as, the preferred first, as "zh-CN" and "en-US".
///
/// # Errors
///
/// When Windows can't say.
pub fn user_languages() -> Result<Vec<String>, CallError> {
    let mut count = 0;
    let mut length = 0;
    // SAFETY: with no buffer the call only writes the count and the length the list needs, to locals.
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, None, &raw mut length) }
        .named("GetUserPreferredUILanguages")?;
    if length == 0 {
        return Ok(Vec::new());
    }
    let mut list = vec![0u16; length as usize];
    // SAFETY: `list` holds the `length` units the call asked for, writes at most that many, and outlives the call.
    unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &raw mut count,
            Some(PWSTR(list.as_mut_ptr())),
            &raw mut length,
        )
    }
    .named("GetUserPreferredUILanguages")?;
    Ok(names(&list))
}

/// The names in a list of names that each end in a zero, the last followed by one more zero.
fn names(list: &[u16]) -> Vec<String> {
    list.split(|&unit| unit == 0)
        .take_while(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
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
    fn a_list_of_names_ends_at_its_empty_name() {
        let list: Vec<u16> = "zh-CN\0en-US\0\0".encode_utf16().collect();
        assert_eq!(names(&list), ["zh-CN", "en-US"]);
        assert_eq!(names(&[0, 0]), Vec::<String>::new());
        assert_eq!(names(&[]), Vec::<String>::new());
    }

    #[test]
    fn the_user_has_a_display_language() {
        assert!(user_languages().is_ok_and(|names| !names.is_empty()));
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
