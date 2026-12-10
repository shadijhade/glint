use super::*;
use crate::testing;
use crate::updater::files::READY_FILE;
use crate::updater::source::FetchError;
use crate::updater::tests::{
    CLOCK, Failure, INSTALLER, PUBKEY, Rig, SIG_GOOD, SIG_LEGACY, SIG_NO_VERSION, SIG_OLD_VERSION, SIG_OTHER_KEY,
    Setup, answer, check, first_bytes, idle, install, lock, manifests, offered, quitting, read, rig, rig_with, runs,
    settle, start, temp_dir, tick, turn_clock,
};
use reqwest::StatusCode;
use std::sync::atomic::Ordering as AtomicOrdering;

#[gpui_kit::test]
fn a_newer_version_is_found_once_and_told_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert_eq!(
        read(cx, &rig, |u| u.available().map(|a| a.version.clone())).as_deref(),
        Some("0.99.0")
    );
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Install }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    // It keeps looking (a newer release could come), and says nothing more about this one.
    check(cx, &rig, false);
    assert_eq!(rig.fake.asked(), vec!["manifest", "manifest"]);
    assert_eq!(rig.events.borrow().len(), 1);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_newer_release_takes_the_place_of_the_one_offered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.98.0", SIG_OLD_VERSION);
    check(cx, &rig, false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert_eq!(
        read(cx, &rig, |u| u.available().map(|a| a.version.clone())).as_deref(),
        Some("0.99.0")
    );
    let told: Vec<String> = rig
        .events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            UpdaterEvent::Found { version, .. } => Some(version.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(told, ["0.98.0", "0.99.0"]);
    // An older answer (a cache that lags) doesn't take it back.
    rig.fake.serve("0.98.0", SIG_OLD_VERSION);
    check(cx, &rig, false);
    assert_eq!(
        read(cx, &rig, |u| u.available().map(|a| a.version.clone())).as_deref(),
        Some("0.99.0")
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_download_overtaken_by_a_newer_version_is_dropped_with_its_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.98.0", SIG_OLD_VERSION);
    check(cx, &rig, false);
    // Install starts 0.98.0's download, and a check finds 0.99.0 while it comes in.
    let release = rig.fake.hold();
    install(cx, &rig);
    first_bytes(cx, &rig);
    cx.update(|cx| {
        rig.updater
            .update(cx, |u, cx| u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx));
    });
    drop(release);
    settle(cx, |_| rig.fake.finished() == 1);
    idle(cx);
    assert_eq!(
        read(cx, &rig, |u| u.available().map(|a| a.version.clone())).as_deref(),
        Some("0.99.0")
    );
    assert_eq!(
        read(cx, &rig, |u| u.downloaded().map(Path::to_path_buf)),
        None,
        "0.98.0's file never waits as 0.99.0's"
    );
    let work = rig.dir.join("work");
    for left in [
        "Glint_0.98.0_x64-setup.exe",
        "Glint_0.98.0_x64-setup.exe.part",
        READY_FILE,
    ] {
        assert!(!work.join(left).exists(), "{left} was left");
    }
    // Its progress notice goes, 0.99.0 is told about, and 0.98.0 is never said to be ready.
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [
                UpdaterEvent::Found { version: first, .. },
                progress @ ..,
                UpdaterEvent::Replaced,
                UpdaterEvent::Found { version: newer, offer: Offer::Install },
            ] if first == "0.98.0" && newer == "0.99.0"
                && !progress.is_empty()
                && progress.iter().all(|event| matches!(event, UpdaterEvent::Downloading { .. }))
        ),
        "{:?}",
        rig.events.borrow()
    );
    // Install now gets 0.99.0's own file, and runs it.
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(runs(&rig)[0].0, work.join("Glint_0.99.0_x64-setup.exe"));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn what_an_offer_left_is_removed_off_the_windows_thread(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.98.0", SIG_OLD_VERSION);
    check(cx, &rig, true);
    rig.say_yes.set(false);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    let work = rig.dir.join("work");
    let left = [work.join("Glint_0.98.0_x64-setup.exe"), work.join(READY_FILE)];
    // A newer version takes its place, and its files wait for a background thread.
    cx.update(|cx| {
        rig.updater
            .update(cx, |u, cx| u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx));
    });
    assert!(left.iter().all(|file| file.exists()), "removed on the window's thread");
    settle(cx, |_| left.iter().all(|file| !file.exists()));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_download_looks_at_what_an_earlier_try_kept_off_the_windows_thread(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, true);
    let work = rig.dir.join("work");
    std::fs::create_dir_all(&work).expect("the updates folder");
    std::fs::write(work.join("Glint_0.99.0_x64-setup.exe.part"), &INSTALLER[..10]).expect("a part");
    install(cx, &rig);
    assert_eq!(rig.fake.downloads(), 0, "started from the window's thread");
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(*lock(&rig.fake.froms), [10], "picked up where the earlier try stopped");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_download_the_person_asked_for_goes_on_with_the_setup_program_signed_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_LEGACY);
    check(cx, &rig, false);
    // Install starts the download, and a check finds the release signed again while it comes in.
    let release = rig.fake.hold();
    install(cx, &rig);
    first_bytes(cx, &rig);
    cx.update(|cx| {
        rig.updater
            .update(cx, |u, cx| u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx));
    });
    drop(release);
    settle(cx, |_| *rig.quit.borrow() == 1);
    // What the first download kept is another build's, so the second starts from the beginning.
    assert_eq!(*lock(&rig.fake.froms), [0, 0]);
    assert_eq!(
        read(cx, &rig, |u| u
            .available()
            .and_then(|a| a.installer.as_ref())
            .map(|i| i.signature.clone()))
        .as_deref(),
        Some(SIG_GOOD)
    );
    assert_eq!(runs(&rig)[0].1, "/P /UPDATE /R /ARGS");
    assert!(
        !rig.events.borrow().iter().any(|e| matches!(e, UpdaterEvent::Replaced)),
        "the progress shown goes on: {:?}",
        rig.events.borrow()
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_secondary_window_never_looks_for_updates_greets_or_writes_the_marks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\"));
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_GOOD);
    start(cx, &rig);
    cx.update(|cx| rig.updater.update(cx, |u, cx| u.check(true, cx)));
    idle(cx);
    assert!(rig.fake.asked().is_empty(), "nothing asked of the feed or GitHub");
    assert!(read(cx, &rig, |u| u.available().is_none()
        && matches!(u.status(), Status::Idle)));
    assert!(rig.events.borrow().is_empty());
    assert!(!rig.dir.join("updater.json").exists(), "no marks written");
    assert!(matches!(quitting(cx, &rig), Ok(false)));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_version_already_told_about_is_not_told_again_after_a_restart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    // The run before told about 0.99.0 and wrote it down.
    std::fs::write(
        rig.dir.join("updater.json"),
        r#"{"lastVersion":"0.9.5","noticed":"0.99.0"}"#,
    )
    .expect("write");
    start(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.available().is_some()));
    assert!(rig.events.borrow().is_empty(), "{:?}", rig.events.borrow());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_look_that_answers_while_start_up_reads_the_marks_waits_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    let marks = rig.dir.join("updater.json");
    // The last run started the setup program for 0.99.0, and 0.9.5 is still what runs.
    std::fs::write(&marks, r#"{"lastVersion":"0.9.5","installing":"0.99.0"}"#).expect("write");
    cx.update(|cx| {
        rig.updater.update(cx, |u, cx| {
            u.start(cx);
            u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx);
            assert!(u.available().is_none(), "acted on before the marks were read");
        });
    });
    settle(cx, |cx| read(cx, &rig, |u| u.available().is_some()));
    idle(cx);
    assert_eq!(
        read_marks(&marks).installing.as_deref(),
        Some("0.99.0"),
        "the installing mark was saved over"
    );
    // That version doesn't install again without the person.
    assert_eq!(read(cx, &rig, Updater::waits), Some(Waits::Retry));
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Install }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    assert_eq!(manifests(&rig), 0, "the answer counts as start-up's look");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_manual_check_says_nothing_but_shows_the_outcome(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    check(cx, &rig, true);
    assert!(read(cx, &rig, |u| matches!(u.status(), Status::Latest)));
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, true);
    assert!(read(cx, &rig, |u| u.available().is_some()));
    assert!(
        rig.events.borrow().is_empty(),
        "a check the person asked for needs no notice"
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_older_or_equal_version_leaves_the_status_latest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.99.0", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert!(read(cx, &rig, |u| matches!(u.status(), Status::Latest)));
    assert!(read(cx, &rig, |u| u.available().is_none()));
    assert!(rig.events.borrow().is_empty());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_failed_check_is_quiet_and_can_be_tried_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    *lock(&rig.fake.manifest) = Err(Failure::Offline);
    check(cx, &rig, false);
    let status = read(cx, &rig, |u| u.status().clone());
    assert!(
        matches!(
            &status,
            Status::Failed(error) if matches!(
                **error,
                CheckError::Fetch(FetchError::Status { status: StatusCode::INTERNAL_SERVER_ERROR, .. })
            )
        ),
        "{status:?}"
    );
    assert!(rig.events.borrow().is_empty());
    *lock(&rig.fake.manifest) = Ok(None);
    check(cx, &rig, true);
    assert!(read(cx, &rig, |u| matches!(u.status(), Status::Latest)));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn glint_looks_again_by_the_wall_clock_and_sooner_after_a_failure(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    check(cx, &rig, false);
    assert_eq!(manifests(&rig), 1);
    // A tick within the hour asks nothing (time asleep counts: it is the wall clock).
    turn_clock(Duration::from_mins(50));
    tick(cx, &rig);
    assert_eq!(manifests(&rig), 1);
    turn_clock(Duration::from_mins(11));
    tick(cx, &rig);
    assert_eq!(manifests(&rig), 2, "an hour on, it looks again");
    // Offline: the next look comes ten minutes later, not an hour.
    rig.fake.fail(Failure::Offline);
    turn_clock(CHECK_EVERY);
    tick(cx, &rig);
    assert_eq!(manifests(&rig), 3);
    assert!(matches!(read(cx, &rig, |u| u.status().clone()), Status::Failed(_)));
    turn_clock(RETRY_AFTER);
    tick(cx, &rig);
    assert_eq!(manifests(&rig), 4);
    // A clock turned back counts as long ago.
    CLOCK.fetch_sub(3 * 24 * 3600, AtomicOrdering::SeqCst);
    tick(cx, &rig);
    assert_eq!(manifests(&rig), 5);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn coming_back_to_the_window_after_a_while_looks_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    let shown = |cx: &mut TestAppContext| {
        cx.update(|cx| rig.updater.update(cx, Updater::window_shown));
        settle(cx, |cx| read(cx, &rig, |u| !matches!(u.status(), Status::Checking)));
    };
    shown(cx);
    assert_eq!(manifests(&rig), 0, "the start looks first");
    check(cx, &rig, false);
    turn_clock(Duration::from_mins(5));
    shown(cx);
    assert_eq!(manifests(&rig), 1);
    turn_clock(LOOK_AGAIN_AFTER_AWAY);
    shown(cx);
    assert_eq!(manifests(&rig), 2);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn the_store_copy_never_looks_and_never_installs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::Store, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    assert!(read(cx, &rig, |u| matches!(u.status(), Status::Store)));
    check(cx, &rig, true);
    check(cx, &rig, false);
    install(cx, &rig);
    cx.run_until_parked();
    assert!(read(cx, &rig, |u| matches!(u.status(), Status::Store)));
    assert!(read(cx, &rig, |u| u.available().is_none()));
    assert!(
        rig.fake.asked().is_empty(),
        "the Store's copy asks nobody: {:?}",
        rig.fake.asked()
    );
    assert_eq!(runs(&rig), Vec::<(PathBuf, String)>::new());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_debug_build_never_updates(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::Off, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, true);
    assert!(read(cx, &rig, |u| matches!(u.status(), Status::Off)));
    assert_eq!(rig.fake.asked(), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn installing_downloads_with_progress_checks_the_signature_asks_and_runs_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    // It asked the questions before quitting, once, and only after the signature passed.
    assert_eq!(*rig.asked.borrow(), 1);
    let runs = runs(&rig);
    assert_eq!(runs.len(), 1);
    let (path, parameters) = &runs[0];
    assert_eq!(
        parameters, "/P /UPDATE /R /ARGS",
        "restarted with its window, its tabs as kept"
    );
    assert_eq!(std::fs::read(path).expect("the downloaded file"), INSTALLER);
    assert_eq!(path, &rig.dir.join("work").join("Glint_0.99.0_x64-setup.exe"));
    assert!(rig.dir.join("work").join(READY_FILE).exists(), "kept for a later start");
    // The progress went out in steps ending at 100, then the rest of the story in order.
    let events = rig.events.borrow().clone();
    let percents: Vec<Option<u8>> = events
        .iter()
        .filter_map(|e| match e {
            UpdaterEvent::Downloading { percent, .. } => Some(*percent),
            _ => None,
        })
        .collect();
    assert_eq!(percents.first(), Some(&Some(0)));
    assert_eq!(percents.last(), Some(&Some(100)));
    assert!(percents.windows(2).all(|w| w[0] <= w[1]), "{percents:?}");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UpdaterEvent::Ready { version, waits: None } if version == "0.99.0")),
        "{events:?}"
    );
    assert!(
        matches!(events.last(), Some(UpdaterEvent::Installing { version }) if version == "0.99.0"),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_bad_signature_is_refused_and_nothing_runs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (signature, refusal) in [
        (SIG_OTHER_KEY, Refusal::WrongKey),
        (
            SIG_OLD_VERSION,
            Refusal::WrongVersion {
                signed: "0.98.0".into(),
                announced: "0.99.0".into(),
            },
        ),
        (SIG_NO_VERSION, Refusal::NoSignedVersion),
    ] {
        let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
        rig.fake.serve("0.99.0", signature);
        check(cx, &rig, true);
        install(cx, &rig);
        settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
        let refused = read(cx, &rig, |u| match u.install_error() {
            Some(InstallError::Refused(refused)) => Some(refused.clone()),
            _ => None,
        });
        assert_eq!(refused, Some(refusal));
        assert!(runs(&rig).is_empty(), "a refused update must not run");
        assert_eq!(*rig.asked.borrow(), 0, "nothing to ask about");
        assert_eq!(*rig.quit.borrow(), 0);
        assert_eq!(read(cx, &rig, Updater::install_state), Install::None);
        // The refused file is gone, and the person can still get it by hand.
        assert!(read(cx, &rig, |u| u.downloaded().is_none()));
        let work = rig.dir.join("work");
        let left = std::fs::read_dir(&work).map_or(0, |d| d.flatten().count());
        assert_eq!(left, 0, "the refused download was left in {}", work.display());
        assert!(matches!(rig.events.borrow().last(), Some(UpdaterEvent::Failed { .. })));
        let _ = std::fs::remove_dir_all(&rig.dir);
    }
}

#[test]
fn a_download_that_cannot_be_flushed_to_disk_is_neither_checked_nor_picked_up_again() {
    let dir = temp_dir("flush");
    let name = "Glint_0.99.0_x64-setup.exe";
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, INSTALLER).expect("the whole download");
    // A handle that may only read can't be flushed.
    let file = std::fs::File::open(&part).expect("the part");
    let tickets = Tickets::default();
    let ticket = tickets.take();
    let ending = Ending {
        target: Arc::new(Mutex::new(Target::written(&dir, name, file, INSTALLER.len() as u64))),
        tickets,
        ticket,
        record: ReadyRecord {
            version: "0.99.0".into(),
            file: name.into(),
            url: format!("{RELEASES}/download/v0.99.0/{name}"),
            signature: SIG_GOOD.into(),
        },
        key: PUBKEY.into(),
        dir: dir.clone(),
    };
    let ended = ending.end(Ok(()));
    assert!(
        matches!(
            ended,
            Some(Err(InstallError::Download(DownloadError::Save(PartError::Flush(_)))))
        ),
        "{ended:?}"
    );
    for left in [format!("{name}.part"), name.to_string(), READY_FILE.to_string()] {
        assert!(!dir.join(&left).exists(), "{left} was left");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn a_tampered_download_is_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.fake.payload) = b"MZ pretend installer for Glint 0.99.0 plus malware".to_vec();
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    assert!(read(cx, &rig, |u| matches!(
        u.install_error(),
        Some(InstallError::Refused(Refusal::Mismatch))
    )));
    assert_eq!(runs(&rig), Vec::<(PathBuf, String)>::new());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_download_that_breaks_off_is_picked_up_where_it_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.fake.download_error) = Some(Failure::Offline);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    assert!(read(cx, &rig, |u| matches!(
        u.install_error(),
        Some(InstallError::Download(DownloadError::Fetch(FetchError::Http(_))))
    )));
    let said = read(cx, &rig, |u| u.install_error().map(ToString::to_string)).unwrap_or_default();
    assert!(said.starts_with("The download failed: error sending request"), "{said}");
    assert_eq!(runs(&rig), Vec::<(PathBuf, String)>::new());
    let part = rig.dir.join("work").join("Glint_0.99.0_x64-setup.exe.part");
    let kept = std::fs::metadata(&part).expect("what came is kept").len();
    assert!(kept > 0 && kept < INSTALLER.len() as u64, "{kept}");
    // Trying again asks for the rest only, and ends with the whole file.
    *lock(&rig.fake.download_error) = None;
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(lock(&rig.fake.froms).clone(), [0, kept]);
    let (path, _) = runs(&rig).remove(0);
    assert_eq!(std::fs::read(path).expect("the file"), INSTALLER);
    assert!(!part.exists());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_server_that_answers_with_another_part_is_asked_for_the_whole_file_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.fake.download_error) = Some(Failure::Offline);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    let part = rig.dir.join("work").join("Glint_0.99.0_x64-setup.exe.part");
    let kept = std::fs::metadata(&part).expect("what came is kept").len();
    // Asked for the rest, the server answers with another part of the file.
    *lock(&rig.fake.download_error) = None;
    *lock(&rig.fake.wrong_part) = true;
    install(cx, &rig);
    settle(cx, |cx| {
        read(cx, &rig, |u| {
            matches!(
                u.install_error(),
                Some(InstallError::Download(DownloadError::WrongPart))
            )
        })
    });
    assert!(!part.exists(), "what was kept can't be picked up");
    // The next try asks for the whole file, and gets it.
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(lock(&rig.fake.froms).clone(), [0, kept, 0]);
    let (path, _) = runs(&rig).remove(0);
    assert_eq!(std::fs::read(path).expect("the file"), INSTALLER);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_server_that_sends_it_whole_again_is_taken_from_the_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.fake.ranges) = false;
    *lock(&rig.fake.download_error) = Some(Failure::Offline);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    *lock(&rig.fake.download_error) = None;
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    let (path, _) = runs(&rig).remove(0);
    assert_eq!(
        std::fs::read(path).expect("the file"),
        INSTALLER,
        "not the kept part twice"
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn saying_no_to_the_questions_keeps_the_download_and_install_asks_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    rig.say_yes.set(false);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(*rig.asked.borrow(), 1);
    assert!(runs(&rig).is_empty(), "the copy that is still running said no");
    assert_eq!(*rig.quit.borrow(), 0);
    // The copy finished: Install asks again, and doesn't download again.
    rig.say_yes.set(true);
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(*rig.asked.borrow(), 2);
    assert_eq!(rig.fake.downloads(), 1);
    assert_eq!(runs(&rig).len(), 1);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

/// A rig whose updates install by themselves, with 0.98.0 in and checked, and Restart now pressed: the questions
/// before quitting wait for [`answer`].
fn asked_about_0_98(cx: &mut TestAppContext) -> Rig {
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.98.0", SIG_OLD_VERSION);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    rig.answer_later.set(true);
    install(cx, &rig);
    idle(cx);
    assert_eq!(*rig.asked.borrow(), 1);
    rig
}

fn offered_version(cx: &mut TestAppContext, rig: &Rig) -> Option<String> {
    read(cx, rig, |u| u.available().map(|available| available.version.clone()))
}

#[gpui_kit::test]
fn a_yes_installs_the_version_asked_about_though_a_newer_one_came_out_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = asked_about_0_98(cx);
    // A look finds 0.99.0 before the person answers.
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    idle(cx);
    answer(cx, &rig, true);
    settle(cx, |_| *rig.quit.borrow() == 1);
    let agreed = rig.dir.join("work").join("Glint_0.98.0_x64-setup.exe");
    assert_eq!(runs(&rig), [(agreed, "/P /UPDATE /R /ARGS".to_string())]);
    assert_eq!(rig.fake.downloads(), 1, "0.99.0 waits for a look after the answer");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn after_a_no_a_newer_version_takes_the_place_of_the_one_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = asked_about_0_98(cx);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert_eq!(
        offered_version(cx, &rig).as_deref(),
        Some("0.98.0"),
        "the question is open"
    );
    answer(cx, &rig, false);
    // The next look offers 0.99.0, which comes in by itself.
    check(cx, &rig, false);
    settle(cx, |cx| {
        offered_version(cx, &rig).as_deref() == Some("0.99.0")
            && read(cx, &rig, |u| u.install_state() == Install::Ready)
    });
    assert_eq!(runs(&rig), Vec::<(PathBuf, String)>::new());
    assert_eq!(*rig.quit.borrow(), 0);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_setup_program_that_will_not_start_leaves_glint_running(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.recorded.fail) = Some(LaunchError::Denied);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    assert_eq!(
        *rig.quit.borrow(),
        0,
        "Glint keeps running when the installer didn't start"
    );
    assert!(matches!(
        rig.events.borrow().last(),
        Some(UpdaterEvent::Failed { error, url })
            if matches!(**error, InstallError::Launch(LaunchError::Denied)) && url.ends_with("/tag/v0.99.0")
    ));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_setup_program_that_did_not_start_waits_to_be_run_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.recorded.fail) = Some(LaunchError::Denied);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    // The checked file waits as it did, and nothing counts as an install that didn't take.
    assert_eq!(read(cx, &rig, Updater::install_state), Install::Ready);
    assert_eq!(read_marks(&rig.dir.join("updater.json")).installing, None);
    *lock(&rig.recorded.fail) = None;
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(rig.fake.downloads(), 1, "not downloaded again");
    assert_eq!(runs(&rig)[0].0, rig.dir.join("work").join("Glint_0.99.0_x64-setup.exe"));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_setup_program_that_is_gone_is_downloaded_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.recorded.fail) = Some(LaunchError::Missing);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    assert_eq!(read(cx, &rig, Updater::install_state), Install::None);
    *lock(&rig.recorded.fail) = None;
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(rig.fake.downloads(), 2);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_file_swapped_after_it_was_checked_is_not_run(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    rig.say_yes.set(false);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    // Someone replaces the checked file while the question is open.
    let path = read(cx, &rig, |u| u.downloaded().map(Path::to_path_buf)).expect("the checked file");
    std::fs::write(&path, b"MZ something else entirely").expect("swap");
    rig.say_yes.set(true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    assert_eq!(runs(&rig), Vec::<(PathBuf, String)>::new());
    assert_eq!(*rig.quit.borrow(), 0);
    assert!(!path.exists(), "the swapped file is removed");
    assert!(!rig.dir.join("work").join(READY_FILE).exists(), "and its record");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn copies_that_cannot_install_themselves_open_the_release_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::LinkOnly, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, true);
    assert!(read(cx, &rig, |u| u.available().is_some_and(|a| a.installer.is_none())));
    install(cx, &rig);
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/shadijhade/glint/releases/tag/v0.99.0")
    );
    assert_eq!(rig.fake.downloads(), 0);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn the_first_start_after_an_update_greets_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // Ran 0.9.5 before, runs 0.10.0 now.
    let rig = rig(cx, Policy::SelfUpdating, "0.10.0", false);
    std::fs::write(rig.dir.join("updater.json"), r#"{"lastVersion":"0.9.5"}"#).expect("write");
    start(cx, &rig);
    settle(cx, |_| !rig.events.borrow().is_empty());
    assert!(
        matches!(rig.events.borrow().as_slice(), [UpdaterEvent::Updated { version }] if version == "0.10.0"),
        "{:?}",
        rig.events.borrow()
    );
    // It wrote the new version down, so the next start is quiet.
    settle(cx, |_| {
        std::fs::read_to_string(rig.dir.join("updater.json")).is_ok_and(|text| text.contains("0.10.0"))
    });
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_fresh_install_says_nothing_but_a_returning_person_is_greeted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fresh = rig(cx, Policy::SelfUpdating, "0.10.0", false);
    start(cx, &fresh);
    settle(cx, |cx| read(cx, &fresh, |u| matches!(u.status(), Status::Latest)));
    assert!(fresh.events.borrow().is_empty());
    // It wrote the version down, so a later start knows this one ran.
    settle(cx, |_| fresh.dir.join("updater.json").exists());
    let _ = std::fs::remove_dir_all(&fresh.dir);

    // Settings from a version that kept no version of its own: an update, by its settings.
    let returning = rig(cx, Policy::SelfUpdating, "0.10.0", true);
    start(cx, &returning);
    settle(cx, |_| !returning.events.borrow().is_empty());
    assert!(
        matches!(returning.events.borrow().as_slice(), [UpdaterEvent::Updated { version }] if version == "0.10.0"),
        "{:?}",
        returning.events.borrow()
    );
    let _ = std::fs::remove_dir_all(&returning.dir);
}

#[gpui_kit::test]
fn going_back_to_an_older_copy_is_not_greeted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The setup program's 0.13.1 ran last; now Scoop's older 0.12.0 starts.
    let rig = rig(cx, Policy::SelfUpdating, "0.12.0", true);
    std::fs::write(rig.dir.join("updater.json"), r#"{"lastVersion":"0.13.1"}"#).expect("write");
    start(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| matches!(u.status(), Status::Latest)));
    assert!(rig.events.borrow().is_empty(), "{:?}", rig.events.borrow());
    let _ = std::fs::remove_dir_all(&rig.dir);
}
