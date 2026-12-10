//! Detects whether the service is installed and turns it on or off by running its executable elevated.

use crate::install::StepError;
use crate::win;
use std::ffi::OsStr;
use std::io;
use std::path::Path;

/// Whether the service is registered with Windows (running or not).
#[must_use]
pub fn installed() -> bool {
    win::service_exists(crate::SERVICE_NAME)
}

/// Why the service's executable couldn't be run elevated, or what failed once it ran.
#[derive(Debug, thiserror::Error)]
pub enum ElevatedError {
    /// The UAC prompt was declined.
    #[error("{}", crate::CANCELLED)]
    Cancelled,
    /// The executable couldn't be started, or waiting for it failed.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The executable ran and this step failed.
    #[error(transparent)]
    Step(#[from] StepError),
}

impl From<win::ElevateError> for ElevatedError {
    fn from(e: win::ElevateError) -> Self {
        match e {
            win::ElevateError::Cancelled => ElevatedError::Cancelled,
            win::ElevateError::Io(e) => ElevatedError::Io(e),
        }
    }
}

/// Runs `exe args` elevated, with the UAC prompt shown over `owner`, waits for it to finish and returns its exit
/// code.
///
/// # Errors
///
/// `Cancelled` when the UAC prompt is declined, and `Io` when `exe` can't be started, or its exit code can't be read.
pub(crate) fn run_elevated(exe: &Path, args: &OsStr, owner: Option<isize>) -> Result<u32, ElevatedError> {
    Ok(win::run_elevated(exe, args, owner)?)
}

/// Installs and starts the service for the current user from the executable bundled with the app. `package` is
/// the package family when this is the Microsoft Store copy (store.rs).
///
/// # Errors
///
/// `Io` when the user's SID can't be read or `bundled` can't be run elevated, `Cancelled` when the prompt is
/// declined, and `Step` when the installer fails at a step.
pub fn enable(bundled: &Path, owner: Option<isize>, package: Option<&str>) -> Result<(), ElevatedError> {
    let sid = win::current_user_sid()?;
    match run_elevated(bundled, OsStr::new(&install_args(&sid, package)), owner)? {
        0 => Ok(()),
        code => Err(StepError::from_exit_code(code).into()),
    }
}

pub(super) fn install_args(sid: &str, package: Option<&str>) -> String {
    let package = package.map_or(String::new(), |family| format!(" --package {family}"));
    format!("install --allow-sid {sid}{package}")
}

/// Stops and removes the service and its snapshots.
///
/// # Errors
///
/// As `enable`.
pub fn disable(bundled: &Path, owner: Option<isize>) -> Result<(), ElevatedError> {
    match run_elevated(bundled, OsStr::new("uninstall"), owner)? {
        0 => Ok(()),
        code => Err(StepError::from_exit_code(code).into()),
    }
}
