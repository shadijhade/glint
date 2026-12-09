use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

// ---- Running the installer --------------------------------------------------------------------------------

/// NSIS reads `/x` as its own switch, so an argument with a slash, space or tab is quoted; the rest is the
/// C runtime's quoting (the plugin's `escape_nsis_current_exe_arg`, from the standard library's).
fn escape_nsis_arg(arg: &[u16]) -> Vec<u16> {
    let quote = arg.is_empty()
        || arg
            .iter()
            .any(|&c| c == u16::from(b' ') || c == u16::from(b'\t') || c == u16::from(b'/'));
    let mut out = Vec::with_capacity(arg.len() + 2);
    if quote {
        out.push(u16::from(b'"'));
    }
    let mut backslashes = 0usize;
    for &c in arg {
        if c == u16::from(b'\\') {
            backslashes += 1;
        } else {
            if c == u16::from(b'"') {
                // n+1 backslashes ahead of an inner quote make 2n+1.
                out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    if quote {
        // n backslashes ahead of the closing quote make 2n.
        out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
        out.push(u16::from(b'"'));
    }
    out
}

/// What happens once the setup program (or Scoop) is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Relaunch {
    /// Restart now: the setup program shows its progress, then Glint starts with its window. No folders are
    /// passed (a `--tray` start would come back hidden): the tabs come back as Glint keeps them.
    Window,
    /// After a start in the tray: silent, and Glint starts again in the tray, as it was.
    Tray,
    /// Glint was quitting: silent, and nothing starts.
    No,
}

/// The setup program's command line for `relaunch`: passive (`/P`, a progress bar) or silent (`/S`), as an update
/// (`/UPDATE`, which hooks.nsh and the installer template treat as "keep everything"), then `/R /ARGS …` when Glint
/// starts again. The spelling and order are the Tauri plugin's, which the installer template reads.
#[must_use]
pub(super) fn installer_parameters(relaunch: Relaunch) -> Vec<u16> {
    match relaunch {
        Relaunch::Window => command_line("/P", Some(&[])),
        Relaunch::Tray => command_line("/S", Some(&[wide("--tray")])),
        Relaunch::No => command_line("/S", None),
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `<mode> /UPDATE`, then `/R /ARGS <args>` when Glint starts again, each argument quoted the way NSIS wants.
fn command_line(mode: &str, restart: Option<&[Vec<u16>]>) -> Vec<u16> {
    let mut parts = vec![wide(mode), wide("/UPDATE")];
    if let Some(args) = restart {
        parts.push(wide("/R"));
        parts.push(wide("/ARGS"));
        parts.extend(args.iter().map(|arg| escape_nsis_arg(arg)));
    }
    parts.join(&u16::from(b' '))
}

/// Why Windows didn't start the setup program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum LaunchError {
    /// The file isn't there any more (`ShellExecuteW` answered 2 or 3, file or path not found).
    #[error("The downloaded installer is gone")]
    Missing,
    /// Access was denied (5), usually because the administrator prompt was declined.
    #[error("Windows didn't let the installer start (was its administrator prompt declined?)")]
    Denied,
    /// Another failure, with `ShellExecuteW`'s answer (at most 32).
    #[error("Windows couldn't start the installer (code {0})")]
    Failed(isize),
}

/// What the updater asks of Windows. [`Windows`] is the real one; tests record what it would have done.
pub(super) trait Launcher: Send + Sync + 'static {
    /// Runs `installer` with `parameters` (UTF-16, no terminator) and returns once Windows has started it.
    ///
    /// # Errors
    ///
    /// When Windows doesn't start the installer.
    fn launch(&self, installer: &Path, parameters: &[u16]) -> Result<(), LaunchError>;
    /// Starts `program` with `args` in `dir`, with no window and apart from Glint, so that it outlives it (the
    /// Scoop helper).
    ///
    /// # Errors
    ///
    /// When the process can't be started.
    fn spawn_hidden(&self, program: &Path, args: &[OsString], dir: &Path) -> io::Result<()>;
    /// Whether another process runs this same Glint.exe that this one didn't start: the setup program would
    /// close it, so nothing installs by itself meanwhile.
    fn others_running(&self) -> bool;
    /// Whether Windows is signing out or shutting down: no installer starts then.
    fn session_ending(&self) -> bool;
}

/// What the updater asks of Windows, for real.
pub(super) struct Windows;

impl Launcher for Windows {
    /// Starts the setup program with `ShellExecuteW`, as the plugin did.
    fn launch(&self, installer: &Path, parameters: &[u16]) -> Result<(), LaunchError> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;
        use windows::core::{PCWSTR, w};
        let file: Vec<u16> = installer.as_os_str().encode_wide().chain(Some(0)).collect();
        let parameters: Vec<u16> = parameters.iter().copied().chain(Some(0)).collect();
        // SAFETY: both strings are NUL-terminated and outlive the call; ShellExecuteW copies what it needs.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(file.as_ptr()),
                PCWSTR(parameters.as_ptr()),
                PCWSTR::null(),
                SW_SHOW,
            )
        };
        // Values up to 32 are errors (it returns an HINSTANCE for old reasons).
        let code = result.0 as isize;
        if code > 32 {
            return Ok(());
        }
        Err(match code {
            2 | 3 => LaunchError::Missing,
            5 => LaunchError::Denied,
            _ => LaunchError::Failed(code),
        })
    }

    fn spawn_hidden(&self, program: &Path, args: &[OsString], dir: &Path) -> io::Result<()> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let spawn = |flags: u32| {
            Command::new(program)
                .args(args)
                .current_dir(dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(flags)
                .spawn()
        };
        // Out of any job Glint was started in (one that ends its processes with it), when the job allows that.
        spawn(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
            .or_else(|_| spawn(CREATE_NO_WINDOW))
            .map(|_| ())
    }

    fn others_running(&self) -> bool {
        other_glints()
    }

    fn session_ending(&self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
        // SAFETY: reads a system metric; no pointers involved.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }
}

/// Whether a process other than this one and the helpers it started (the sizing and document workers) runs this
/// same Glint.exe. Another install's Glint.exe (a Scoop copy) doesn't count: the setup program leaves it alone.
fn other_glints() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(name) = exe.file_name().map(|name| name.to_string_lossy().to_lowercase()) else {
        return false;
    };
    let me = std::process::id();
    // SAFETY: a snapshot of the processes, read entry by entry into a correctly sized struct and closed here.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: glint_model::num::size_u32::<PROCESSENTRY32W>(),
            ..Default::default()
        };
        let mut found = false;
        let mut more = Process32FirstW(snapshot, &raw mut entry).is_ok();
        while more && !found {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let file = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            if file == name && entry.th32ProcessID != me && entry.th32ParentProcessID != me {
                found = runs(entry.th32ProcessID, &exe);
            }
            more = Process32NextW(snapshot, &raw mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

/// Whether process `pid` runs the program at `exe`.
fn runs(pid: u32, exe: &Path) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;
    let mut buffer = [0u16; 1024];
    let mut len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: the handle is opened and closed here; the buffer and its length outlive the call.
    let read = unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let read =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &raw mut len).is_ok();
        let _ = CloseHandle(process);
        read
    };
    if !read {
        return false;
    }
    let theirs = PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize]));
    match (std::fs::canonicalize(&theirs), std::fs::canonicalize(exe)) {
        (Ok(a), Ok(b)) => a == b,
        _ => theirs.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy()),
    }
}

#[cfg(test)]
mod tests;
