//! Update failures as the window says them, in whole sentences in its language. The errors' `Display` stays English
//! for the crash log.

use super::files::PartError;
use super::installer::LaunchError;
use super::model::InstallError;
use super::signature::Refusal;
use super::source::{CheckError, DownloadError, FetchError};
use crate::t;
use gpui_kit::SharedString;
use std::error::Error;
use std::io;

impl InstallError {
    /// Why the update didn't install, as the failure notice says it.
    pub(crate) fn message(&self) -> SharedString {
        match self {
            InstallError::Download(error) => download(error),
            InstallError::Empty => t!("The download was empty."),
            InstallError::Refused(refusal) => refused(refusal),
            InstallError::Keep(error) => not_saved(os_reason(error)),
            InstallError::Launch(LaunchError::Missing) => t!("The downloaded installer is gone."),
            InstallError::Launch(LaunchError::Denied) => {
                t!("Windows didn't let the installer start. Was its administrator prompt declined?")
            }
            InstallError::Launch(LaunchError::Failed(code)) => {
                t!("Windows couldn't start the installer (code {code}).", code = code)
            }
            InstallError::Helper(error) => match os_reason(error) {
                Some(reason) => t!("Couldn't hand the update to Scoop: {reason}", reason = reason),
                None => t!("Couldn't hand the update to Scoop."),
            },
            InstallError::Scoop { said: Some(said) } => t!("Scoop didn't update Glint. It said: {said}", said = said),
            InstallError::Scoop { said: None } => t!("Scoop didn't update Glint."),
            InstallError::Unmarked(error) => match os_reason(error) {
                Some(reason) => t!(
                    "The update didn't install by itself, because Glint couldn't save to its data folder: {reason}",
                    reason = reason
                ),
                None => t!("The update didn't install by itself, because Glint couldn't save to its data folder."),
            },
        }
    }
}

impl CheckError {
    /// Why the check failed, as About says it.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "About's check row (about.rs) is to show it in place of the error's English"
        )
    )]
    pub(crate) fn message(&self) -> SharedString {
        match self {
            CheckError::Fetch(error) => fetch(error),
            CheckError::Release(_) => t!("GitHub's answer couldn't be read."),
            CheckError::Task(_) => t!("The check stopped unexpectedly."),
        }
    }
}

fn download(error: &DownloadError) -> SharedString {
    match error {
        DownloadError::NotHttps => t!("The update isn't offered over a secure connection."),
        DownloadError::Fetch(error) => fetch(error),
        DownloadError::WrongPart => t!("The server sent another part of the update than the one asked for."),
        DownloadError::Save(PartError::TooBig) => t!("The update is bigger than any Glint installer."),
        DownloadError::Save(PartError::Resume) => t!("Couldn't pick up the download where it stopped."),
        DownloadError::Save(error @ (PartError::Folder(_) | PartError::Write(_) | PartError::Flush(_))) => {
            not_saved(os_reason(error))
        }
        DownloadError::Save(PartError::NotStarted | PartError::Withdrawn) | DownloadError::Task(_) => {
            t!("The download stopped unexpectedly.")
        }
    }
}

fn fetch(error: &FetchError) -> SharedString {
    match error {
        FetchError::NoTls => t!("Secure connections aren't set up in this build."),
        FetchError::Http(error) if error.is_timeout() => t!("The server took too long to answer."),
        FetchError::Http(error) if error.is_connect() || error.is_request() => {
            t!("Couldn't reach the server. Are you online?")
        }
        FetchError::Http(_) => t!("The connection to the server failed."),
        FetchError::Status { status, .. } => t!("The server answered with status {code}.", code = status.as_u16()),
        FetchError::Empty => t!("GitHub answered with nothing."),
    }
}

fn refused(refusal: &Refusal) -> SharedString {
    match refusal {
        Refusal::BadKey => t!("This copy of Glint has no usable update key."),
        Refusal::BadSignature => t!("The update's signature can't be read, so it wasn't installed."),
        Refusal::WrongKey => t!("The update wasn't signed by Glint's key, so it wasn't installed."),
        Refusal::Mismatch => t!("The download doesn't match its signature, so it wasn't installed."),
        Refusal::NoSignedVersion => t!("The update's signature doesn't name its version, so it wasn't installed."),
        Refusal::WrongVersion { signed, announced } => t!(
            "The update was signed as version {signed} but announced as {announced}, so it wasn't installed.",
            signed = signed,
            announced = announced
        ),
        // The file couldn't be read or isn't a Windows program. The text it carries is English.
        Refusal::Unreadable(_) => t!("The download couldn't be read as a Windows program, so it wasn't installed."),
    }
}

fn not_saved(reason: Option<String>) -> SharedString {
    match reason {
        Some(reason) => t!("Couldn't save the update: {reason}", reason = reason),
        None => t!("Couldn't save the update."),
    }
}

/// Windows' words for the call that failed under `error`, which come in Windows' display language; none when no
/// Windows call failed.
fn os_reason(error: &(dyn Error + 'static)) -> Option<String> {
    std::iter::successors(Some(error), |&error| error.source())
        .filter_map(|error| error.downcast_ref::<io::Error>())
        .find(|error| error.raw_os_error().is_some())
        .map(ToString::to_string)
}

#[cfg(test)]
mod tests;
