use super::*;
use crate::updater::PUBLIC_KEY;
use crate::updater::files::{PartError, Target, file_name};
use crate::updater::installer::Launcher;
use crate::updater::installer::Windows;
use crate::updater::model::locked;
use crate::updater::signature::verify_file;
use crate::updater::tests::{Failure, Fake, block_on, lock, offline_error, temp_dir, version};
use std::sync::Mutex;

#[test]
fn offline_failures_are_recognised_by_their_kind() {
    let fetch = |error| CheckError::Fetch(error).looks_offline();
    let status = |status| FetchError::Status { what: "GitHub", status };
    let refused = glint_core::host::async_runtime::block_on(offline_error());
    assert!(fetch(FetchError::Http(refused)));
    for offline in [
        StatusCode::REQUEST_TIMEOUT,
        StatusCode::GATEWAY_TIMEOUT,
        StatusCode::NETWORK_AUTHENTICATION_REQUIRED,
    ] {
        assert!(fetch(status(offline)), "{offline}");
    }
    for online in [StatusCode::FORBIDDEN, StatusCode::INTERNAL_SERVER_ERROR] {
        assert!(!fetch(status(online)), "{online}");
    }
    let client = reqwest::Client::builder().no_proxy().build().expect("a client");
    assert!(!fetch(FetchError::Http(
        client.get("http://[").build().expect_err("no address")
    )));
    assert!(!fetch(FetchError::Empty));
    let unreadable = from_github("nope", &version("0.9.5")).expect_err("not JSON");
    assert!(!CheckError::Release(unreadable).looks_offline());
}

#[test]
fn a_build_without_secure_connections_is_not_taken_for_offline() {
    assert!(!CheckError::Fetch(FetchError::NoTls).looks_offline());
}

#[test]
fn a_failing_status_is_said_with_its_number_and_reason() {
    let said = |what, code| {
        FetchError::Status {
            what,
            status: StatusCode::from_u16(code).expect("a status"),
        }
        .to_string()
    };
    assert_eq!(said("GitHub", 404), "GitHub answered 404 Not Found");
    assert_eq!(
        said("The download", 503),
        "The download answered 503 Service Unavailable"
    );
    assert_eq!(said("GitHub", 599), "GitHub answered 599");
}

#[test]
fn a_newer_version_in_the_manifest_is_offered_with_its_installer() {
    let fake = Fake::new();
    fake.serve("0.99.0", "c2ln");
    let found = block_on(find(&*fake, Policy::SelfUpdating, &version("0.9.5"))).expect("a check");
    let found = found.expect("an update");
    assert_eq!(found.version, "0.99.0");
    assert_eq!(found.url, "https://github.com/shadijhade/glint/releases/tag/v0.99.0");
    assert!(found.installer.is_some());
    assert_eq!(fake.asked(), vec!["manifest"]);
}

#[test]
fn the_same_or_an_older_version_is_not_an_update() {
    for served in ["0.9.5", "0.9.4", "0.8.0"] {
        let fake = Fake::new();
        fake.serve(served, "c2ln");
        let found = block_on(find(&*fake, Policy::SelfUpdating, &version("0.9.5"))).expect("a check");
        assert_eq!(found, None, "{served} is not newer than 0.9.5");
        // The manifest answered, so GitHub is not asked.
        assert_eq!(fake.asked(), vec!["manifest"]);
    }
}

#[test]
fn a_feed_that_says_nothing_newer_is_believed() {
    let fake = Fake::new();
    let found = block_on(find(&*fake, Policy::SelfUpdating, &version("0.9.5"))).expect("a check");
    assert_eq!(found, None);
    assert_eq!(fake.asked(), vec!["manifest"]);
}

#[test]
fn an_unreadable_manifest_falls_back_to_github_without_an_installer() {
    for manifest in [
        Err(Failure::Status(StatusCode::NOT_FOUND)),
        Ok(Some("<html>".to_string())),
    ] {
        let fake = Fake::new();
        *lock(&fake.manifest) = manifest;
        *lock(&fake.github) =
            Ok(r#"{"tag_name":"v0.10.0","html_url":"https://github.com/x/releases/tag/v0.10.0"}"#.into());
        let found = block_on(find(&*fake, Policy::SelfUpdating, &version("0.9.5"))).expect("a check");
        let found = found.expect("an update from GitHub");
        assert_eq!(found.version, "0.10.0");
        assert_eq!(found.url, "https://github.com/x/releases/tag/v0.10.0");
        assert!(found.installer.is_none(), "GitHub's answer can only link");
        assert_eq!(fake.asked(), vec!["manifest", "github"]);
    }
}

#[test]
fn copies_that_do_not_install_themselves_read_the_feed_without_its_installer() {
    // The feed is a release file, which GitHub doesn't count against its API's hourly limit.
    for policy in [Policy::LinkOnly, Policy::Scoop] {
        let fake = Fake::new();
        fake.serve("0.99.0", "c2ln");
        let found = block_on(find(&*fake, policy, &version("0.9.5"))).expect("a check");
        let found = found.expect("an update");
        assert!(found.installer.is_none());
        assert_eq!(found.url, "https://github.com/shadijhade/glint/releases/tag/v0.99.0");
        assert_eq!(fake.asked(), vec!["manifest"]);
    }
}

#[test]
fn githubs_fallback_takes_only_plain_newer_releases() {
    let current = version("0.9.5");
    let ask = |json: &str| from_github(json, &current).expect("readable");
    assert!(ask(r#"{"tag_name":"v0.9.5"}"#).is_none());
    assert!(ask(r#"{"tag_name":"v0.9.4"}"#).is_none());
    assert!(
        ask(r#"{"tag_name":"v1.0.0-beta"}"#).is_none(),
        "pre-releases are not offered"
    );
    assert!(ask(r#"{"tag_name":"nightly"}"#).is_none());
    assert!(ask("{}").is_none());
    assert_eq!(ask(r#"{"tag_name":"0.10.0"}"#).expect("newer").version, "0.10.0");
    assert!(from_github("nope", &current).is_err());
}

#[test]
fn when_both_fail_the_check_fails_with_githubs_reason() {
    let fake = Fake::new();
    *lock(&fake.manifest) = Err(Failure::Offline);
    let failed = glint_core::host::async_runtime::block_on(find(&*fake, Policy::SelfUpdating, &version("0.9.5")));
    let error = failed.expect_err("neither answered");
    assert!(
        matches!(
            error,
            CheckError::Fetch(FetchError::Status {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                ..
            })
        ),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "GitHub answered 500 Internal Server Error");
}

#[test]
fn windows_answers_whether_the_connection_is_metered_without_falling_over() {
    // Either answer is right on some PC; what matters is that the Windows Runtime call returns.
    let _ = HttpSource::new(|| {}).metered();
    assert!(
        !Windows.session_ending(),
        "this test isn't running while Windows signs out"
    );
}

/// The real feed and the real key, over the network: the latest release reads, its setup program is offered,
/// a download asked to start near its end gets exactly the rest (what picks up a broken-off download), and
/// the whole file passes the signature check with the key built in. `cargo test -p glint-ui --lib --
/// --ignored the_real_release` runs it.
#[test]
#[ignore = "uses the network: GitHub's latest release"]
fn the_real_release_reads_resumes_and_passes_its_signature() {
    use glint_core::host::async_runtime::block_on as block;
    let source = HttpSource::new(glint_core::tools::install_tls_provider);
    let found = block(find(&source, Policy::SelfUpdating, &version("0.0.1")))
        .expect("the feed reads")
        .expect("a release");
    let installer = found.installer.clone().expect("the setup program and its signature");
    eprintln!("latest: {} at {}", found.version, installer.url);

    // The last 1000 bytes only.
    let total = Arc::new(Mutex::new((None, 0usize, 0u64)));
    let seen = total.clone();
    let probe: Sink = Box::new(move |piece| {
        let mut seen = locked(&seen);
        match piece {
            Piece::Start { from, total } => *seen = (total, seen.1, from),
            Piece::Bytes(bytes) => seen.1 += bytes.len(),
        }
        Ok(())
    });
    // A first answer tells the size; ask again from 1000 bytes before the end.
    let sized: Sink = Box::new({
        let total = total.clone();
        move |piece| {
            if let Piece::Start { total: size, .. } = piece {
                locked(&total).0 = size;
                // Any refusal stops the download, and the size is all this one is for.
                return Err(PartError::TooBig);
            }
            Ok(())
        }
    });
    let _ = block(source.download(installer.url.clone(), 0, sized));
    let size = locked(&total).0.expect("GitHub says how big it is");
    block(source.download(installer.url.clone(), size - 1000, probe)).expect("the rest comes");
    let (whole, received, from) = *locked(&total);
    assert_eq!(
        (whole, received as u64, from),
        (Some(size), 1000, size - 1000),
        "picked up exactly there"
    );

    // The whole file, checked as an install would check it.
    let dir = temp_dir("real");
    let target = Arc::new(Mutex::new(Target::new(&dir, &file_name(&installer.url))));
    let (progress, _heard) = async_channel::unbounded();
    let sink: Sink = {
        let target = target.clone();
        Box::new(move |piece| locked(&target).take(piece, &progress))
    };
    block(source.download(installer.url.clone(), 0, sink)).expect("it downloads");
    let (received, part) = {
        let mut target = locked(&target);
        (target.close().expect("flushed"), target.part().to_path_buf())
    };
    assert_eq!(received, Some(size));
    assert_eq!(std::fs::metadata(&part).map(|m| m.len()).ok(), Some(size));
    verify_file(&part, &installer.signature, PUBLIC_KEY, &found.version).expect("signed with Glint's key");
    let _ = std::fs::remove_dir_all(dir);
}
