//! Detects whether the service is installed and turns it on or off by running its executable elevated.

use crate::install::StepError;
use crate::{Names, access, store, win};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

/// Whether the service is registered with Windows (running or not), under the current names or the former ones.
#[must_use]
pub fn installed() -> bool {
    Names::ALL.into_iter().any(|names| win::service_exists(names.service))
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
    match run_elevated(bundled, &install_args(&sid, package), owner)? {
        0 => Ok(()),
        code => Err(StepError::from_exit_code(code).into()),
    }
}

pub(super) fn install_args(sid: &str, package: Option<&str>) -> OsString {
    let mut args = OsString::from(format!("install --allow-sid {sid}"));
    if let Some(family) = package.filter(|family| store::split(family).is_some()) {
        args.push(" --package ");
        // Quoted, so nothing in the family reads as another argument.
        args.push(access::quote(OsStr::new(family)));
    }
    args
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn the_store_package_is_one_quoted_argument() {
        assert_eq!(
            install_args("S-1-5-18", Some("Glint.Test_4cqh9yg7jc6m4")),
            OsString::from(r#"install --allow-sid S-1-5-18 --package "Glint.Test_4cqh9yg7jc6m4""#)
        );
        // What isn't a package family is left out, so it can't add arguments.
        assert_eq!(
            install_args("S-1-5-18", Some("Glint_X --allow-sid S-1-1-0")),
            OsString::from("install --allow-sid S-1-5-18")
        );
    }
}
