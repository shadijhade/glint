use glint_core::plugins::serves_an_agent;
use glint_win::process::{self, RunningProcess};
use glint_win::shell::open::{self, ProgramError};
use glint_win::system_information;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::Path;

/// NSIS reads `/x` as its own switch, so an argument with a slash, space or tab is quoted, and the rest follows the
/// C runtime's quoting rules.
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

impl Relaunch {
    /// Whether the setup program runs silently, with nobody asking for it or watching.
    #[must_use]
    pub(super) fn unattended(self) -> bool {
        self != Relaunch::Window
    }
}

/// Where the setup program unpacks the new files in a portable copy's folder. It has the same name for it in
/// portable.nsh.
const UNPACKED: &str = "glint-update";

/// The setup program's command line for `relaunch`: passive (`/P`, a progress bar) or silent (`/S`), as an update
/// (`/UPDATE`, which hooks.nsh and the installer template treat as "keep everything"), then `/R /ARGS …` when Glint
/// starts again. For the copy in the folder `portable` it only changes the files there (`/UNPACK`, and `/D=…` at the
/// end). The installer template reads this spelling and order.
#[must_use]
pub(super) fn installer_parameters(relaunch: Relaunch, portable: Option<&Path>) -> Vec<u16> {
    match relaunch {
        Relaunch::Window => command_line("/P", Some(&[]), portable),
        Relaunch::Tray => command_line("/S", Some(&[wide("--tray")]), portable),
        Relaunch::No => command_line("/S", None, portable),
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `<mode> /UPDATE`, with `/UNPACK` for the copy in the folder `portable`, then `/R /ARGS <args>` when Glint starts again,
/// each argument quoted the way NSIS wants.
fn command_line(mode: &str, restart: Option<&[Vec<u16>]>, portable: Option<&Path>) -> Vec<u16> {
    let mut parts = vec![wide(mode), wide("/UPDATE")];
    if portable.is_some() {
        parts.push(wide("/UNPACK"));
    }
    if let Some(args) = restart {
        parts.push(wide("/R"));
        parts.push(wide("/ARGS"));
        parts.extend(args.iter().map(|arg| escape_nsis_arg(arg)));
    }
    if let Some(folder) = portable {
        // NSIS takes all that follows for the folder: it has to be the last, and without quotes.
        let folder = folder.join(UNPACKED);
        parts.push(
            wide("/D=")
                .into_iter()
                .chain(folder.as_os_str().encode_wide())
                .collect(),
        );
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

impl From<ProgramError> for LaunchError {
    fn from(error: ProgramError) -> Self {
        match error {
            ProgramError::NotFound => LaunchError::Missing,
            ProgramError::AccessDenied => LaunchError::Denied,
            ProgramError::Other(code) => LaunchError::Failed(code),
        }
    }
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
    fn launch(&self, installer: &Path, parameters: &[u16]) -> Result<(), LaunchError> {
        // The command line is built as UTF-16, which an `OsString` keeps unit for unit.
        Ok(open::program(installer, &OsString::from_wide(parameters))?)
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
        system_information::shutting_down()
    }
}

/// Whether a process other than this one and the helpers it started (the sizing and document workers) runs this
/// same Glint.exe. One that only serves an agent doesn't count, as the setup program ends it, and neither does another
/// install's Glint.exe (a Scoop copy), which that leaves alone. False when Windows can't list the processes or give this
/// program's path.
fn other_glints() -> bool {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't find this program's own path: {error}"));
            return false;
        }
    };
    let Some(name) = exe.file_name() else {
        return false;
    };
    let processes = match process::running() {
        Ok(processes) => processes,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't list the running programs: {error}"));
            return false;
        }
    };
    let me = std::process::id();
    processes
        .iter()
        .any(|process| same_name(&process.exe_file, name) && is_other(process, me, &exe))
}

/// Whether the `process` is a Glint that runs the program at `exe`, beside the one with the id `me` and its helpers.
/// One that only serves an agent is none: an agent can keep it for days, and it has no window and nothing to lose.
fn is_other(process: &RunningProcess, me: u32, exe: &Path) -> bool {
    process.id != me
        && process.parent_id != me
        // Asked first: one that ends meanwhile has no mark any more, and would count then.
        && !serves_an_agent(process.id)
        && runs(process.id, exe)
}

/// Whether two program names are equal ignoring case, compared with `str::to_lowercase` when both are valid Unicode. A
/// name with an unpaired surrogate isn't text, so only ASCII case is ignored in it.
fn same_name(a: &OsStr, b: &OsStr) -> bool {
    match (a.to_str(), b.to_str()) {
        (Some(a), Some(b)) => a.to_lowercase() == b.to_lowercase(),
        _ => a.eq_ignore_ascii_case(b),
    }
}

/// Whether process `pid` runs the program at `exe`.
fn runs(pid: u32, exe: &Path) -> bool {
    process::image_path(pid).is_some_and(|theirs| same_program(&theirs, exe))
}

/// Whether two paths name the same file once resolved, or, when either can't be resolved, are equal ignoring ASCII
/// case.
fn same_program(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

#[cfg(test)]
mod tests;
