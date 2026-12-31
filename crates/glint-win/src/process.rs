//! Processes: whether this one runs as administrator, the package it runs from, how long ago Windows made it and the
//! memory it uses, the processes running and the program another runs, starting one in a folder or with an ordinary
//! program's rights, and waiting for one to end.

pub mod launch;

use crate::error::{CallError, Named};
use crate::security::ordinary;
use crate::sync::wait;
use crate::text::{until_zero, wide};
use glint_num::size_u32;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, ERROR_SUCCESS, FILETIME, HANDLE,
};
use windows::Win32::Storage::Packaging::Appx::{GetCurrentPackageFamilyName, GetPackagePathByFullName};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    STARTUPINFOW, SetProcessWorkingSetSize,
};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::core::{HSTRING, PCWSTR, PWSTR};

// At their old paths too, for callers outside this crate.
pub use crate::locale::user_languages;
pub use crate::system_information::windows_build;

/// Whether this process runs with an administrator's rights, as it does when elevated.
#[must_use]
pub fn is_admin() -> bool {
    // SAFETY: no arguments.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Whether this process runs with an administrator's rights only because every program of the user does: Windows has no
/// others for them. So it is where User Account Control is off, and for the Administrator account that comes with
/// Windows. Not so where it was started as administrator, beside programs that aren't.
#[must_use]
pub fn is_always_admin() -> bool {
    is_admin() && ordinary::has_one_token().unwrap_or_default()
}

/// The family name (`Name_PublisherId`) of the MSIX package this process runs from. `None` when it runs from none.
#[must_use]
pub fn package_family_name() -> Option<OsString> {
    let mut name = [0u16; 256];
    let mut len = u32::try_from(name.len()).unwrap_or(u32::MAX);
    // SAFETY: `name` has the `len` units the call is told of, and both outlive the call.
    let status = unsafe { GetCurrentPackageFamilyName(&raw mut len, Some(PWSTR(name.as_mut_ptr()))) };
    // APPMODEL_ERROR_NO_PACKAGE when it runs from none. `len` counts the closing null.
    if status != ERROR_SUCCESS {
        return None;
    }
    name.get(..(len as usize).saturating_sub(1)).map(OsString::from_wide)
}

/// The folder of the installed MSIX package whose full name (`Name_Version_Architecture_Resource_PublisherId`) is
/// `name`. `None` when there is none.
#[must_use]
pub fn package_path(name: &str) -> Option<PathBuf> {
    let name = HSTRING::from(name);
    let mut path = vec![0u16; 260];
    for _ in 0..2 {
        let mut len = u32::try_from(path.len()).unwrap_or(u32::MAX);
        // SAFETY: the name ends in a zero, and `path` has the `len` units the call is told of. All outlive the call.
        let status = unsafe { GetPackagePathByFullName(&name, &raw mut len, Some(PWSTR(path.as_mut_ptr()))) };
        match status {
            ERROR_SUCCESS => return Some(PathBuf::from(OsString::from_wide(until_zero(&path)))),
            // `len` is how many units it takes.
            ERROR_INSUFFICIENT_BUFFER => path.resize(len as usize, 0),
            _ => return None,
        }
    }
    None
}

/// The session of Windows that this process is in: everybody who is signed in has one of their own.
///
/// # Errors
///
/// When Windows doesn't say.
pub fn session() -> Result<u32, CallError> {
    let mut session = 0;
    // SAFETY: `session` is a live local that the call fills in.
    unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) }.named("ProcessIdToSessionId")?;
    Ok(session)
}

/// The path of the program process `pid` runs. `None` when the process has ended or Windows won't say.
#[must_use]
pub fn image_path(pid: u32) -> Option<PathBuf> {
    image_path_from(pid, 260)
}

/// The longest path Windows has, in UTF-16 units with its NUL.
const LONGEST_PATH: usize = 32_768;

/// [`image_path`], read into a buffer of `units` UTF-16 units first, and into bigger ones while Windows says the path
/// doesn't fit.
fn image_path_from(pid: u32, units: usize) -> Option<PathBuf> {
    // SAFETY: no pointers. The handle it gives is owned below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    // SAFETY: a handle just opened, which nothing else owns or closes.
    let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let mut path = vec![0u16; units];
    loop {
        let mut size = u32::try_from(path.len()).unwrap_or(u32::MAX);
        // SAFETY: the handle is open until `process` is dropped, after the call; `path` has the `size` units the call
        // is told of.
        let read = unsafe {
            QueryFullProcessImageNameW(
                HANDLE(process.as_raw_handle()),
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &raw mut size,
            )
        };
        match read {
            Ok(()) => {
                let path = path.get(..size as usize)?;
                return (!path.is_empty()).then(|| PathBuf::from(OsString::from_wide(path)));
            }
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() && path.len() < LONGEST_PATH => {
                path.resize((path.len() * 2).min(LONGEST_PATH), 0);
            }
            Err(_) => return None,
        }
    }
}

/// A process that ran when [`running`] listed them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProcess {
    /// The process id.
    pub id: u32,
    /// The id of the process that started it, which may have ended since. Another process may have that id now.
    pub parent_id: u32,
    /// The file name of the program it runs, such as `Glint.exe`, without its folder.
    pub exe_file: OsString,
}

impl RunningProcess {
    /// The process that `entry` describes, with its program name kept whole.
    fn from_entry(entry: &PROCESSENTRY32W) -> Self {
        Self {
            id: entry.th32ProcessID,
            parent_id: entry.th32ParentProcessID,
            exe_file: OsString::from_wide(until_zero(&entry.szExeFile)),
        }
    }
}

/// The processes running now, read from a snapshot that is closed before this returns.
///
/// # Errors
///
/// When Windows can't take the snapshot or read it.
pub fn running() -> Result<Vec<RunningProcess>, CallError> {
    // SAFETY: no pointers. The handle it gives is owned below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.named("CreateToolhelp32Snapshot")?;
    // SAFETY: a handle just made, which nothing else owns or closes.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_u32::<PROCESSENTRY32W>(),
        ..Default::default()
    };
    let mut processes = Vec::new();
    let mut first = true;
    while next_entry(snapshot.as_handle(), &mut entry, first)? {
        processes.push(RunningProcess::from_entry(&entry));
        first = false;
    }
    Ok(processes)
}

/// Reads the next entry of a process `snapshot` into `entry`, or the first one when `first`, and returns whether there
/// was one.
///
/// # Errors
///
/// When Windows can't read the snapshot.
fn next_entry(snapshot: BorrowedHandle<'_>, entry: &mut PROCESSENTRY32W, first: bool) -> Result<bool, CallError> {
    let snapshot = HANDLE(snapshot.as_raw_handle());
    let read = if first {
        // SAFETY: the snapshot is open while it is borrowed, and `entry` has its size set, which the call requires.
        unsafe { Process32FirstW(snapshot, entry) }.named("Process32FirstW")
    } else {
        // SAFETY: the snapshot is open while it is borrowed, and `entry` has its size set, which the call requires.
        unsafe { Process32NextW(snapshot, entry) }.named("Process32NextW")
    };
    match read {
        Ok(()) => Ok(true),
        Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => Ok(false),
        Err(error) => Err(error),
    }
}

/// How long ago Windows made this process. `None` when Windows won't say.
#[must_use]
pub fn age() -> Option<Duration> {
    let (mut made, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the out-parameters are locals the call writes, and the pseudo-handle needs no closing.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut made,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    }
    .ok()?;
    // SAFETY: no arguments. The time comes back by value.
    let now = unsafe { GetSystemTimePreciseAsFileTime() };
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    // A FILETIME counts 100 ns.
    Some(Duration::from_nanos(
        ticks(now).saturating_sub(ticks(made)).saturating_mul(100),
    ))
}

/// The memory a process uses, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    /// What of it is in RAM now, with the pages it shares with other processes.
    pub working_set: usize,
    /// The most `working_set` has been.
    pub peak_working_set: usize,
    /// What it has for itself alone, in RAM or not.
    pub private: usize,
}

/// The memory this process uses. `None` when Windows won't say.
#[must_use]
pub fn memory() -> Option<Memory> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_u32::<PROCESS_MEMORY_COUNTERS_EX>(),
        ..Default::default()
    };
    // SAFETY: the call takes either of the two structures and writes as much as `cb` says, which is the size of this
    // one, a local that outlives the call. The pseudo-handle needs no closing.
    let read = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), counters.cb) };
    read.as_bool().then_some(Memory {
        working_set: counters.WorkingSetSize,
        peak_working_set: counters.PeakWorkingSetSize,
        private: counters.PrivateUsage,
    })
}

/// Hands the pages this process has in RAM back to Windows. They stay the process's own, and each comes back at its
/// next use: from RAM, while Windows has not needed it for anything else. For a time when nothing of the process is
/// looked at, so that what it read and drew then is in nobody's way.
pub fn rest_memory() {
    // SAFETY: the pseudo-handle of this process needs no closing, and the two sizes are the ones Windows documents
    // for taking as many pages out of the working set as it can.
    let rested = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    // Refused, the pages stay where they are, as they did before.
    drop(rested);
}

/// Starts the command line `command` in the folder `folder`, as File Explorer starts an app's command, and returns
/// without waiting for it.
///
/// # Errors
///
/// When Windows can't start it.
pub fn start_in(command: &OsStr, folder: &Path) -> Result<(), CallError> {
    let mut line = wide(command);
    let startup = STARTUPINFOW {
        cb: size_u32::<STARTUPINFOW>(),
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: `line` is a NUL-terminated buffer of its own, which `CreateProcessW` may write to; the folder is a
    // NUL-terminated `HSTRING`; `startup` has its size set and `process` is a local the call fills; all outlive the
    // call.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT,
            None,
            &HSTRING::from(folder.as_os_str()),
            &raw const startup,
            &raw mut process,
        )
    }
    .named("CreateProcessW")?;
    // Closed in this order when dropped: the thread's handle, then the process's.
    // SAFETY: `CreateProcessW` just gave this caller both handles, which nothing else owns or closes.
    let _handles = unsafe {
        (
            OwnedHandle::from_raw_handle(process.hThread.0),
            OwnedHandle::from_raw_handle(process.hProcess.0),
        )
    };
    Ok(())
}

/// Why a process couldn't be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// No process has that id: it has ended, or never ran.
    #[error("there is no such process")]
    NoSuchProcess,
    /// A call to Windows failed.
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
    use std::sync::{Mutex, PoisonError};

    /// A path longer than the buffer it is first read into comes back whole. It came back as none.
    #[test]
    fn a_program_path_that_doesnt_fit_is_read_again_whole() {
        let own = image_path_from(std::process::id(), 4).expect("this process's program");
        assert!(own.as_os_str().len() > 4);
        assert_eq!(Some(own), image_path(std::process::id()));
    }

    /// The tests that read the process's memory, one at a time: each takes and gives back a block that the other
    /// would count as its own.
    static MEMORY: Mutex<()> = Mutex::new(());

    #[test]
    fn memory_in_use_is_counted() {
        const BLOCK: usize = 64 << 20;
        let _alone = MEMORY.lock().unwrap_or_else(PoisonError::into_inner);
        let before = memory().expect("Windows says");
        let block = std::hint::black_box(vec![1u8; BLOCK]);
        let with = memory().expect("Windows says");
        // Half of it: the other tests run in this process too, and may let go of some meanwhile.
        assert!(with.private > before.private + BLOCK / 2, "{before:?} {with:?}");
        assert!(with.peak_working_set >= with.working_set, "{with:?}");
        drop(block);
    }

    #[test]
    fn rested_memory_is_out_of_ram_and_all_there() {
        const BLOCK: usize = 32 << 20;
        let _alone = MEMORY.lock().unwrap_or_else(PoisonError::into_inner);
        let block = std::hint::black_box(vec![7u8; BLOCK]);
        let before = memory().expect("Windows says");
        rest_memory();
        let rested = memory().expect("Windows says");
        // The block alone was in RAM before. The other tests run in this process too and bring pages back meanwhile,
        // but not that many in a moment.
        assert!(
            rested.working_set + BLOCK / 2 < before.working_set,
            "{before:?} {rested:?}"
        );
        assert!(
            rested.private + BLOCK / 2 > before.private,
            "it is all still the process's: {before:?} {rested:?}"
        );
        assert!(block.iter().all(|&byte| byte == 7));
    }

    #[test]
    fn a_test_runs_from_no_package() {
        assert_eq!(package_family_name(), None);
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
    fn a_snapshot_entry_keeps_every_unit_of_the_program_name() {
        let mut entry = PROCESSENTRY32W {
            th32ProcessID: 8,
            th32ParentProcessID: 4,
            ..Default::default()
        };
        let name = [0x0061, 0xD800, 0x002E, 0x0065, 0x0078, 0x0065];
        entry.szExeFile[..name.len()].copy_from_slice(&name);
        // What follows the zero isn't part of the name.
        entry.szExeFile[name.len() + 1] = 0x007A;
        assert_eq!(
            RunningProcess::from_entry(&entry),
            RunningProcess {
                id: 8,
                parent_id: 4,
                exe_file: OsString::from_wide(&name),
            }
        );
        entry.szExeFile = [0x0078; 260];
        assert_eq!(
            RunningProcess::from_entry(&entry).exe_file,
            OsString::from("x".repeat(260)),
            "a name that fills the buffer has no zero"
        );
    }

    #[test]
    fn this_process_and_a_child_are_listed_with_their_programs() {
        // Until its input closes, cmd waits for commands.
        let mut child = Command::new("cmd")
            .arg("/q")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("cmd starts");
        let listed = running();
        drop(child.stdin.take());
        let _ = child.wait();
        let listed = listed.expect("the processes running");
        let me = listed
            .iter()
            .find(|process| process.id == std::process::id())
            .expect("this process is listed");
        let program = std::env::current_exe().expect("this program's path");
        assert_eq!(Some(me.exe_file.as_os_str()), program.file_name());
        let cmd = listed
            .iter()
            .find(|process| process.id == child.id())
            .expect("the child is listed");
        assert_eq!(cmd.parent_id, std::process::id());
        assert!(cmd.exe_file.eq_ignore_ascii_case("cmd.exe"), "{:?}", cmd.exe_file);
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
    fn this_process_is_older_than_a_moment_ago() {
        let first = age().expect("this process's age");
        std::thread::sleep(Duration::from_millis(20));
        let then = age().expect("this process's age");
        assert!(
            first > Duration::ZERO && then >= first + Duration::from_millis(15),
            "{first:?} then {then:?}"
        );
    }

    #[test]
    fn a_command_starts_in_its_folder() {
        let folder = std::env::temp_dir().join(format!("glint-win-start-in-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        start_in(OsStr::new("cmd /c echo started>here.txt"), &folder).expect("cmd starts");
        let written = folder.join("here.txt");
        let read = || {
            std::fs::read_to_string(&written)
                .ok()
                .filter(|text| text.trim() == "started")
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while read().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let text = read();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(text.is_some(), "the command wrote in its folder");
        assert!(start_in(OsStr::new("glint-no-such-program.exe"), &std::env::temp_dir()).is_err());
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
