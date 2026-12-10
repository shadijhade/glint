use super::*;
use crate::persistence;
use crate::updater::feed::from_github;
use crate::updater::files::KeepError;
use crate::updater::model::MarkError;
use crate::updater::scoop::StartError;
use crate::updater::tests::{offline_error, temp_dir, version};
use glint_model::i18n::{Language, speaking};
use reqwest::StatusCode;

/// A failure of the kind Windows reports, with Windows' own words for it.
fn denied() -> io::Error {
    io::Error::from_raw_os_error(5)
}

fn install_failures() -> Vec<InstallError> {
    let mut failures: Vec<InstallError> = [
        DownloadError::NotHttps,
        DownloadError::Fetch(FetchError::NoTls),
        DownloadError::Fetch(FetchError::Status {
            what: "The download",
            status: StatusCode::NOT_FOUND,
        }),
        DownloadError::Fetch(FetchError::Empty),
        DownloadError::WrongPart,
        DownloadError::Save(PartError::TooBig),
        DownloadError::Save(PartError::Folder(denied())),
        DownloadError::Save(PartError::Write(denied())),
        DownloadError::Save(PartError::Resume),
        DownloadError::Save(PartError::NotStarted),
        DownloadError::Save(PartError::Withdrawn),
        DownloadError::Save(PartError::Flush(denied())),
    ]
    .into_iter()
    .map(InstallError::Download)
    .collect();
    failures.extend(
        [
            Refusal::BadKey,
            Refusal::BadSignature,
            Refusal::WrongKey,
            Refusal::Mismatch,
            Refusal::NoSignedVersion,
            Refusal::WrongVersion {
                signed: "0.98.0".into(),
                announced: "0.99.0".into(),
            },
            Refusal::Unreadable("The download isn't a Windows program".into()),
        ]
        .into_iter()
        .map(InstallError::Refused),
    );
    failures.extend([
        InstallError::Empty,
        InstallError::Keep(KeepError::Rename(denied())),
        InstallError::Launch(LaunchError::Missing),
        InstallError::Launch(LaunchError::Denied),
        InstallError::Launch(LaunchError::Failed(31)),
        InstallError::Helper(StartError::Spawn(denied())),
        InstallError::Scoop {
            said: Some("ERROR 'glint' isn't installed.".into()),
        },
        InstallError::Scoop { said: None },
        InstallError::Unmarked(MarkError::NoFile),
    ]);
    failures
}

#[test]
fn every_install_failure_is_said_in_the_windows_language() {
    for failure in install_failures() {
        // The pseudo-language brackets every text it translates.
        let said = speaking(Language::Pseudo, || failure.message());
        assert!(said.starts_with('[') && said.ends_with(']'), "{failure}: {said}");
        let english = speaking(Language::En, || failure.message());
        assert_ne!(
            english,
            failure.to_string(),
            "the window has its own words for {failure:?}"
        );
    }
    let said = |failure: InstallError| speaking(Language::En, || failure.message().to_string());
    assert_eq!(
        said(InstallError::Refused(Refusal::WrongVersion {
            signed: "0.98.0".into(),
            announced: "0.99.0".into(),
        })),
        "The update was signed as version 0.98.0 but announced as 0.99.0, so it wasn't installed."
    );
    assert_eq!(
        said(InstallError::Download(DownloadError::Fetch(FetchError::Status {
            what: "The download",
            status: StatusCode::NOT_FOUND,
        }))),
        "The server answered with status 404."
    );
    assert_eq!(
        said(InstallError::Scoop {
            said: Some("ERROR 'glint' isn't installed.".into())
        }),
        "Scoop didn't update Glint. It said: ERROR 'glint' isn't installed."
    );
}

#[test]
fn a_failure_in_windows_is_said_with_windows_words_for_it() {
    let said = |failure: InstallError| speaking(Language::En, || failure.message().to_string());
    let reason = denied().to_string();
    assert_eq!(
        said(InstallError::Download(DownloadError::Save(PartError::Write(denied())))),
        format!("Couldn't save the update: {reason}")
    );
    assert_eq!(
        said(InstallError::Download(DownloadError::Save(PartError::Flush(denied())))),
        format!("Couldn't save the update: {reason}")
    );
    assert_eq!(
        said(InstallError::Helper(StartError::Folder(denied()))),
        format!("Couldn't hand the update to Scoop: {reason}")
    );
    // Windows' words sit under the saved state's own error when ready.json can't be written.
    let dir = temp_dir("words");
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("in the way");
    std::fs::write(&file, b"a file").expect("a file");
    let unwritable = persistence::write_atomic(&file.join("ready.json"), b"{}").expect_err("a file is no folder");
    let windows = os_reason(&unwritable).expect("Windows said why");
    assert_eq!(
        said(InstallError::Keep(KeepError::Record(unwritable.into()))),
        format!("Couldn't save the update: {windows}")
    );
    let unwritable = persistence::write_atomic(&file.join("updater.json"), b"{}").expect_err("a file is no folder");
    assert_eq!(
        said(InstallError::Unmarked(MarkError::Write(unwritable.into()))),
        format!("The update didn't install by itself, because Glint couldn't save to its data folder: {windows}")
    );
    assert_eq!(
        said(InstallError::Unmarked(MarkError::NoFile)),
        "The update didn't install by itself, because Glint couldn't save to its data folder."
    );
    // English from a library or from Glint isn't put in the sentence.
    assert_eq!(
        said(InstallError::Download(DownloadError::Save(PartError::Write(
            io::Error::other("English words")
        )))),
        "Couldn't save the update."
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_check_is_said_in_the_windows_language() {
    let offline = glint_core::host::async_runtime::block_on(offline_error());
    let client = reqwest::Client::builder().no_proxy().build().expect("a client");
    let unbuilt = client.get("http://[").build().expect_err("no address");
    let unreadable = from_github("nope", &version("0.9.5")).expect_err("not JSON");
    let failures = [
        (
            CheckError::Fetch(FetchError::Http(offline)),
            "Couldn't reach the server. Are you online?",
        ),
        (
            CheckError::Fetch(FetchError::Http(unbuilt)),
            "The connection to the server failed.",
        ),
        (
            CheckError::Fetch(FetchError::Status {
                what: "GitHub",
                status: StatusCode::SERVICE_UNAVAILABLE,
            }),
            "The server answered with status 503.",
        ),
        (CheckError::Fetch(FetchError::Empty), "GitHub answered with nothing."),
        (CheckError::Release(unreadable), "GitHub's answer couldn't be read."),
    ];
    for (failure, english) in failures {
        assert_eq!(speaking(Language::En, || failure.message()), english);
        let said = speaking(Language::Pseudo, || failure.message());
        assert!(said.starts_with('[') && said.ends_with(']'), "{failure}: {said}");
    }
}
