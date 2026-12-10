use super::*;
use crate::testing;
use crate::updater::files::READY_FILE;
use crate::updater::tests::{
    Failure, Rig, SIG_GOOD, SIG_LEGACY, SIG_NO_VERSION, SIG_OLD_VERSION, Setup, check, first_bytes, idle, install,
    lock, offered, quitting, read, rig, rig_with, runs, settle, start, tick, turn_clock,
};
use reqwest::StatusCode;

#[gpui_kit::test]
fn the_feeds_setup_program_takes_the_place_of_githubs_offer_of_the_same_version(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    // The feed fails this once (a timeout on the asset host), and GitHub's API answers without a setup program.
    *lock(&rig.fake.manifest) = Err(Failure::Status(StatusCode::GATEWAY_TIMEOUT));
    *lock(&rig.fake.github) = Ok(format!(
        r#"{{"tag_name":"v0.99.0","html_url":"{}"}}"#,
        Available::release_page("0.99.0")
    ));
    check(cx, &rig, false);
    let installer = |cx: &mut TestAppContext| read(cx, &rig, |u| u.available().map(|a| a.installer.is_some()));
    assert_eq!(installer(cx), Some(false));
    // The next look reads the feed, and the update comes in by itself.
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(installer(cx), Some(true));
    assert_eq!(rig.fake.downloads(), 1);
    // Said once: the ready update isn't told again under the same version.
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Download }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    assert!(matches!(quitting(cx, &rig), Ok(true)));
    assert_eq!(runs(&rig)[0].0, rig.dir.join("work").join("Glint_0.99.0_x64-setup.exe"));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_newer_version_without_a_setup_program_leaves_the_one_that_can_install(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.98.0", SIG_OLD_VERSION);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    // The feed fails this once, and GitHub's API answers with a newer release, without a setup program.
    *lock(&rig.fake.manifest) = Err(Failure::Status(StatusCode::GATEWAY_TIMEOUT));
    *lock(&rig.fake.github) = Ok(format!(
        r#"{{"tag_name":"v0.99.0","html_url":"{}"}}"#,
        Available::release_page("0.99.0")
    ));
    check(cx, &rig, false);
    let offered = |cx: &mut TestAppContext| read(cx, &rig, |u| u.available().map(|a| a.version.clone()));
    assert_eq!(offered(cx).as_deref(), Some("0.98.0"), "the one that can install stays");
    assert_eq!(read(cx, &rig, Updater::install_state), Install::Ready);
    let work = rig.dir.join("work");
    assert!(work.join("Glint_0.98.0_x64-setup.exe").exists());
    assert!(work.join(READY_FILE).exists());
    // A later look reads the feed, which names the newer version's setup program: it comes in and is told about.
    rig.fake.serve("0.99.0", SIG_GOOD);
    turn_clock(CHECK_EVERY);
    tick(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(offered(cx).as_deref(), Some("0.99.0"));
    assert!(!work.join("Glint_0.98.0_x64-setup.exe").exists());
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [
                UpdaterEvent::Ready { version: older, waits: Some(Waits::Quit) },
                UpdaterEvent::Ready { version: newer, waits: Some(Waits::Quit) },
            ] if older == "0.98.0" && newer == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_newer_version_without_a_setup_program_is_offered_once_the_older_one_is_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.98.0", true);
    // GitHub's API answers for a feed that can't be read; with no update on offer, the release page is.
    *lock(&rig.fake.manifest) = Err(Failure::Status(StatusCode::GATEWAY_TIMEOUT));
    *lock(&rig.fake.github) = Ok(format!(
        r#"{{"tag_name":"v0.99.0","html_url":"{}"}}"#,
        Available::release_page("0.99.0")
    ));
    check(cx, &rig, false);
    assert_eq!(
        read(cx, &rig, |u| u
            .available()
            .map(|a| (a.version.clone(), a.installer.is_some()))),
        Some(("0.99.0".to_string(), false))
    );
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Download }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

/// The signature the offer names for its setup program.
fn offered_signature(cx: &mut TestAppContext, rig: &Rig) -> Option<String> {
    read(cx, rig, |u| {
        u.available()
            .and_then(|available| available.installer.as_ref())
            .map(|installer| installer.signature.clone())
    })
}

#[gpui_kit::test]
fn a_setup_program_signed_again_takes_the_place_of_the_one_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_LEGACY);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    // The release's setup program is signed again under the same version.
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert_eq!(rig.fake.downloads(), 2, "the setup program signed again comes in");
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(offered_signature(cx, &rig).as_deref(), Some(SIG_GOOD));
    let record = std::fs::read_to_string(rig.dir.join("work").join(READY_FILE)).unwrap_or_default();
    assert!(record.contains(SIG_GOOD), "{record}");
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Ready { version, waits: Some(Waits::Quit) }] if version == "0.99.0"
        ),
        "told once: {:?}",
        rig.events.borrow()
    );
    assert!(matches!(quitting(cx, &rig), Ok(true)));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_setup_program_refused_for_its_signature_comes_in_once_it_is_signed_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_NO_VERSION);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    // The refused one isn't fetched again by itself.
    turn_clock(CHECK_EVERY);
    tick(cx, &rig);
    assert_eq!(rig.fake.downloads(), 1);
    // The release is signed again under the same version.
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert_eq!(rig.fake.downloads(), 2, "the setup program signed again comes in");
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(offered_signature(cx, &rig).as_deref(), Some(SIG_GOOD));
    assert!(matches!(quitting(cx, &rig), Ok(true)));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_setup_program_signed_again_waits_while_the_one_in_installs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_LEGACY);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    // Glint is on its way out when a look started earlier answers.
    cx.update(|cx| {
        rig.updater
            .update(cx, |u, cx| u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx));
    });
    idle(cx);
    assert_eq!(rig.fake.downloads(), 1, "nothing comes in while it installs");
    assert_eq!(offered_signature(cx, &rig).as_deref(), Some(SIG_LEGACY));
    let file = rig.dir.join("work").join("Glint_0.99.0_x64-setup.exe");
    assert!(file.exists(), "the file it runs stays");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_newer_version_found_while_one_comes_in_by_itself_comes_in_instead(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    let release = rig.fake.hold();
    cx.update(|cx| {
        rig.updater.update(cx, |u, cx| {
            u.found(Ok(Some(offered("0.98.0", SIG_OLD_VERSION))), false, cx);
        });
    });
    first_bytes(cx, &rig);
    cx.update(|cx| {
        rig.updater
            .update(cx, |u, cx| u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx));
    });
    drop(release);
    settle(cx, |cx| {
        rig.fake.finished() == 2 && read(cx, &rig, |u| u.install_state() == Install::Ready)
    });
    idle(cx);
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Ready { version, waits: Some(Waits::Quit) }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    let work = rig.dir.join("work");
    assert_eq!(
        read(cx, &rig, |u| u.downloaded().map(Path::to_path_buf)),
        Some(work.join("Glint_0.99.0_x64-setup.exe"))
    );
    assert!(!work.join("Glint_0.98.0_x64-setup.exe").exists());
    assert!(!work.join("Glint_0.98.0_x64-setup.exe.part").exists());
    let record = std::fs::read_to_string(work.join(READY_FILE)).unwrap_or_default();
    assert!(record.contains("\"version\": \"0.99.0\""), "{record}");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_download_whose_offer_gave_way_before_it_began_is_never_asked_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    cx.update(|cx| {
        rig.updater.update(cx, |u, cx| {
            u.found(Ok(Some(offered("0.98.0", SIG_OLD_VERSION))), false, cx);
            u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx);
        });
    });
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    idle(cx);
    let asked = rig.fake.asked();
    assert!(
        matches!(asked.as_slice(), [only] if only.contains("0.99.0")),
        "{asked:?}"
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_update_comes_in_by_itself_says_it_is_ready_and_restarts_on_a_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    // No progress notices for a download nobody asked for, and nothing runs until someone says so.
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Ready { version, waits: Some(Waits::Quit) }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    assert_eq!(runs(&rig), Vec::<(PathBuf, String)>::new());
    assert_eq!(*rig.quit.borrow(), 0);
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(runs(&rig)[0].1, "/P /UPDATE /R /ARGS");
    assert_eq!(rig.fake.downloads(), 1, "not downloaded twice");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn turning_automatic_updates_on_fetches_an_update_already_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert_eq!(rig.fake.downloads(), 0, "off: it only says so");
    cx.update(|cx| rig.updater.update(cx, |u, cx| u.set_auto(true, cx)));
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(rig.fake.downloads(), 1);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_metered_connection_waits_for_a_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.fake.metered) = true;
    check(cx, &rig, false);
    idle(cx);
    assert_eq!(rig.fake.downloads(), 0);
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Install }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_download_by_itself_that_breaks_off_is_offered_and_tried_again_later(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_GOOD);
    *lock(&rig.fake.download_error) = Some(Failure::Offline);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_error().is_some()));
    // No error notice: the update is offered as it would have been.
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Install }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    *lock(&rig.fake.download_error) = None;
    tick(cx, &rig);
    assert_eq!(rig.fake.downloads(), 1, "not again within ten minutes");
    turn_clock(RETRY_AFTER);
    tick(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(rig.fake.downloads(), 2);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_ready_update_installs_silently_when_glint_quits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert!(matches!(quitting(cx, &rig), Ok(true)));
    let runs = runs(&rig);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1, "/S /UPDATE", "silent, and nothing starts after it");
    assert_eq!(*rig.quit.borrow(), 0, "Glint was quitting anyway");
    assert_eq!(*rig.asked.borrow(), 0);
    // Once is enough.
    assert!(matches!(quitting(cx, &rig), Ok(false)));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_update_that_came_in_after_automatic_updates_went_off_waits_for_restart_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    cx.update(|cx| {
        rig.updater.update(cx, |u, cx| {
            u.found(Ok(Some(offered("0.99.0", SIG_GOOD))), false, cx);
            u.set_auto(false, cx);
        });
    });
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Ready { version, waits: Some(Waits::Restart) }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    assert!(matches!(quitting(cx, &rig), Ok(false)));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_update_that_did_not_start_on_the_way_out_is_not_counted_as_tried(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    *lock(&rig.recorded.fail) = Some(LaunchError::Failed(31));
    assert!(matches!(
        quitting(cx, &rig),
        Err(InstallError::Launch(LaunchError::Failed(31)))
    ));
    assert_eq!(read(cx, &rig, Updater::install_state), Install::Ready);
    assert_eq!(read(cx, &rig, |u| u.marks.installing.clone()), None);
    assert_eq!(read_marks(&rig.dir.join("updater.json")).installing, None);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

/// Puts a folder where the rig's marks file goes, so the marks can't be saved.
fn marks_unwritable(rig: &Rig) {
    let marks = rig.dir.join("updater.json");
    let _ = std::fs::remove_file(&marks);
    std::fs::create_dir(&marks).expect("a folder in the marks file's place");
}

#[gpui_kit::test]
fn an_update_whose_installing_mark_cannot_be_saved_does_not_install_on_the_way_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    idle(cx);
    marks_unwritable(&rig);
    let quit = quitting(cx, &rig);
    assert!(
        matches!(quit, Err(InstallError::Unmarked(MarkError::Write(_)))),
        "{quit:?}"
    );
    assert!(
        runs(&rig).is_empty(),
        "a failed install would be tried again unattended"
    );
    assert_eq!(read(cx, &rig, Updater::install_state), Install::Ready);
    assert_eq!(read(cx, &rig, |u| u.marks.installing.clone()), None);
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_update_whose_installing_mark_cannot_be_saved_waits_after_a_start_in_the_tray(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(
        cx,
        Setup {
            in_tray: true,
            ..Setup::new(Policy::SelfUpdating, "0.9.5").auto()
        },
    );
    rig.fake.serve("0.99.0", SIG_GOOD);
    marks_unwritable(&rig);
    turn_clock(SETTLE);
    check(cx, &rig, false);
    settle(cx, |_| rig.fake.finished() == 1);
    idle(cx);
    assert_eq!(
        runs(&rig),
        Vec::<(PathBuf, String)>::new(),
        "not unseen without its mark"
    );
    assert_eq!(*rig.quit.borrow(), 0);
    // It waits for Restart now, says so, and About can say why.
    assert_eq!(read(cx, &rig, Updater::install_state), Install::Ready);
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Ready { version, waits: Some(Waits::Restart) }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    assert!(read(cx, &rig, |u| matches!(
        u.install_error(),
        Some(InstallError::Unmarked(MarkError::Write(_)))
    )));
    tick(cx, &rig);
    assert!(runs(&rig).is_empty(), "the clock doesn't try it again unseen");
    assert!(matches!(quitting(cx, &rig), Ok(false)), "nor does quitting");
    // Restart now still installs it: the person sees the setup program's progress and its errors.
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(runs(&rig)[0].1, "/P /UPDATE /R /ARGS");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn nothing_installs_on_the_way_out_when_it_should_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let nothing_starts = |cx: &mut TestAppContext, rig: &Rig| matches!(quitting(cx, rig), Ok(false));
    // Off: it waits for a click.
    let rig = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    rig.fake.serve("0.99.0", SIG_GOOD);
    rig.say_yes.set(false);
    check(cx, &rig, true);
    install(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert!(nothing_starts(cx, &rig));
    // On, but Windows is signing out, or another process runs this Glint.exe.
    cx.update(|cx| rig.updater.update(cx, |u, cx| u.set_auto(true, cx)));
    *lock(&rig.recorded.ending) = true;
    assert!(nothing_starts(cx, &rig));
    *lock(&rig.recorded.ending) = false;
    *lock(&rig.recorded.others) = true;
    assert!(nothing_starts(cx, &rig));
    assert_eq!(runs(&rig), Vec::<(PathBuf, String)>::new());
    let _ = std::fs::remove_dir_all(&rig.dir);
    // Nothing downloaded yet.
    let rig = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    *lock(&rig.fake.metered) = true;
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert!(nothing_starts(cx, &rig));
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_checked_update_waits_through_a_restart_and_goes_once_installed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let first = rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
    first.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &first, false);
    settle(cx, |cx| read(cx, &first, |u| u.install_state() == Install::Ready));
    settle(cx, |_| {
        std::fs::read_to_string(first.dir.join("updater.json")).is_ok_and(|t| t.contains("0.99.0"))
    });
    // Glint ends without installing it (the PC shut down); the next start has it, without the network.
    let again = rig_with(
        cx,
        Setup {
            dir: Some(first.dir.clone()),
            ..Setup::new(Policy::SelfUpdating, "0.9.5").auto()
        },
    );
    start(cx, &again);
    settle(cx, |cx| {
        read(cx, &again, |u| {
            u.install_state() == Install::Ready && !matches!(u.status(), Status::Checking)
        })
    });
    assert_eq!(again.fake.downloads(), 0);
    assert_eq!(
        read(cx, &again, |u| u.available().map(|a| a.version.clone())).as_deref(),
        Some("0.99.0")
    );
    assert!(
        again.events.borrow().is_empty(),
        "told once already: {:?}",
        again.events.borrow()
    );
    // Installed: the start of 0.99.0 clears it away.
    let installed = rig_with(
        cx,
        Setup {
            dir: Some(first.dir.clone()),
            ..Setup::new(Policy::SelfUpdating, "0.99.0").auto()
        },
    );
    start(cx, &installed);
    settle(cx, |cx| read(cx, &installed, |u| matches!(u.status(), Status::Latest)));
    let work = first.dir.join("work");
    assert!(!work.join(READY_FILE).exists());
    assert!(!work.join("Glint_0.99.0_x64-setup.exe").exists());
    let _ = std::fs::remove_dir_all(&first.dir);
}

#[gpui_kit::test]
fn after_a_start_in_the_tray_an_update_installs_before_anyone_looks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(
        cx,
        Setup {
            in_tray: true,
            ..Setup::new(Policy::SelfUpdating, "0.9.5").auto()
        },
    );
    rig.fake.serve("0.99.0", SIG_GOOD);
    // Start-up has settled.
    turn_clock(SETTLE);
    check(cx, &rig, false);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(
        runs(&rig)[0].1,
        "/S /UPDATE /R /ARGS --tray",
        "silently, and back in the tray"
    );
    assert_eq!(*rig.asked.borrow(), 0, "nothing to ask: nobody is there");
    assert!(
        !rig.events
            .borrow()
            .iter()
            .any(|e| matches!(e, UpdaterEvent::Ready { waits: Some(_), .. })),
        "nobody to tell"
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

/// A rig started in the tray, with 0.99.0 in and checked within start-up's first seconds: its install waits for
/// start-up to settle, and nothing is said meanwhile.
fn ready_while_start_up_settles(cx: &mut TestAppContext) -> Rig {
    let rig = rig_with(
        cx,
        Setup {
            in_tray: true,
            ..Setup::new(Policy::SelfUpdating, "0.9.5").auto()
        },
    );
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    idle(cx);
    assert!(rig.events.borrow().is_empty(), "{:?}", rig.events.borrow());
    rig
}

/// Start-up has settled, by the wall clock and the timers.
fn let_start_up_settle(cx: &mut TestAppContext) {
    turn_clock(SETTLE);
    cx.executor().advance_clock(SETTLE);
    idle(cx);
}

#[gpui_kit::test]
fn an_update_waiting_for_start_up_to_settle_is_told_when_the_window_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = ready_while_start_up_settles(cx);
    let told = |rig: &Rig| {
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Ready { version, waits: Some(Waits::Quit) }] if version == "0.99.0"
        )
    };
    cx.update(|cx| rig.updater.update(cx, Updater::window_shown));
    assert!(told(&rig), "{:?}", rig.events.borrow());
    // Once start-up has settled, nothing installs, and nothing is said again.
    let_start_up_settle(cx);
    assert!(runs(&rig).is_empty(), "someone is looking");
    assert!(told(&rig), "{:?}", rig.events.borrow());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_update_that_could_not_install_once_start_up_settled_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = ready_while_start_up_settles(cx);
    rig.busy.set(true);
    let_start_up_settle(cx);
    assert!(runs(&rig).is_empty(), "a copy is running");
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Ready { version, waits: Some(Waits::Quit) }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    // Once nothing goes on, it installs unseen as before.
    rig.busy.set(false);
    tick(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(runs(&rig)[0].1, "/S /UPDATE /R /ARGS --tray");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_update_waits_once_the_window_was_opened_or_while_something_goes_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let opened = rig_with(
        cx,
        Setup {
            in_tray: true,
            ..Setup::new(Policy::SelfUpdating, "0.9.5").auto()
        },
    );
    opened.fake.serve("0.99.0", SIG_GOOD);
    turn_clock(SETTLE);
    cx.update(|cx| opened.updater.update(cx, Updater::window_shown));
    check(cx, &opened, false);
    settle(cx, |cx| read(cx, &opened, |u| u.install_state() == Install::Ready));
    idle(cx);
    assert_eq!(runs(&opened), Vec::<(PathBuf, String)>::new());
    assert!(
        opened
            .events
            .borrow()
            .iter()
            .any(|e| matches!(e, UpdaterEvent::Ready { version, waits: Some(Waits::Quit) } if version == "0.99.0"))
    );
    let _ = std::fs::remove_dir_all(&opened.dir);

    let busy = rig_with(
        cx,
        Setup {
            in_tray: true,
            ..Setup::new(Policy::SelfUpdating, "0.9.5").auto()
        },
    );
    busy.fake.serve("0.99.0", SIG_GOOD);
    busy.busy.set(true);
    turn_clock(SETTLE);
    check(cx, &busy, false);
    settle(cx, |cx| read(cx, &busy, |u| u.install_state() == Install::Ready));
    idle(cx);
    assert!(runs(&busy).is_empty(), "a copy is running");
    // The copy ends; the next tick installs it.
    busy.busy.set(false);
    tick(cx, &busy);
    settle(cx, |_| *busy.quit.borrow() == 1);
    assert_eq!(runs(&busy)[0].1, "/S /UPDATE /R /ARGS --tray");
    let _ = std::fs::remove_dir_all(&busy.dir);
}

/// A run before downloaded and checked 0.99.0 and left it waiting in the rig's folder, which the next rig shares.
fn kept_by_a_run_before(cx: &mut TestAppContext) -> Rig {
    let before = rig(cx, Policy::SelfUpdating, "0.9.5", false);
    before.fake.serve("0.99.0", SIG_GOOD);
    before.say_yes.set(false);
    check(cx, &before, false);
    install(cx, &before);
    settle(cx, |cx| read(cx, &before, |u| u.install_state() == Install::Ready));
    before
}

/// The next start of `before`'s copy, which finds 0.99.0 signed `signature` before start-up takes back the file
/// `before` kept.
fn next_start(cx: &mut TestAppContext, before: &Rig, auto: bool, signature: &str) -> Rig {
    let setup = Setup::new(Policy::SelfUpdating, "0.9.5");
    let rig = rig_with(
        cx,
        Setup {
            dir: Some(before.dir.clone()),
            auto,
            ..setup
        },
    );
    rig.fake.serve("0.99.0", signature);
    rig
}

#[gpui_kit::test]
fn a_check_that_answers_before_start_up_takes_the_kept_setup_program_of_its_release(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let before = kept_by_a_run_before(cx);
    let work = before.dir.join("work");
    let kept = work.join("Glint_0.99.0_x64-setup.exe");
    let rig = next_start(cx, &before, true, SIG_GOOD);
    // The check answers first, and 0.99.0 starts coming in again by itself.
    let release = rig.fake.hold();
    check(cx, &rig, false);
    first_bytes(cx, &rig);
    // Start-up takes back the file the run before kept, which the download would only have come to again.
    start(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    drop(release);
    settle(cx, |_| rig.fake.finished() == 1);
    idle(cx);
    assert_eq!(rig.fake.downloads(), 1);
    assert_eq!(
        read(cx, &rig, |u| u.downloaded().map(Path::to_path_buf)),
        Some(kept.clone())
    );
    assert!(
        !work.join("Glint_0.99.0_x64-setup.exe.part").exists(),
        "the part it began goes"
    );
    let record = std::fs::read_to_string(work.join(READY_FILE)).unwrap_or_default();
    assert!(record.contains("\"version\": \"0.99.0\""), "{record}");
    assert!(matches!(quitting(cx, &rig), Ok(true)));
    assert_eq!(runs(&rig)[0].0, kept);
    let _ = std::fs::remove_dir_all(&before.dir);
}

#[gpui_kit::test]
fn an_offer_found_before_start_up_waits_with_the_kept_setup_program_of_its_release(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let before = kept_by_a_run_before(cx);
    let rig = next_start(cx, &before, false, SIG_GOOD);
    // The check answers first, and nothing comes in without a click.
    check(cx, &rig, false);
    assert_eq!(read(cx, &rig, Updater::install_state), Install::None);
    start(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    // Install restarts into it, with nothing downloaded again.
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(rig.fake.downloads(), 0);
    let _ = std::fs::remove_dir_all(&before.dir);
}

#[gpui_kit::test]
fn a_download_the_person_waits_for_is_done_by_the_kept_setup_program_of_its_release(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let before = kept_by_a_run_before(cx);
    let kept = before.dir.join("work").join("Glint_0.99.0_x64-setup.exe");
    let rig = next_start(cx, &before, false, SIG_GOOD);
    // The check answers first, and the person clicks Install.
    let release = rig.fake.hold();
    check(cx, &rig, true);
    install(cx, &rig);
    first_bytes(cx, &rig);
    // Start-up takes back the kept file, and Glint restarts into it as asked.
    start(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    drop(release);
    settle(cx, |_| rig.fake.finished() == 1);
    assert_eq!(rig.fake.downloads(), 1);
    assert_eq!(runs(&rig), [(kept, "/P /UPDATE /R /ARGS".to_string())]);
    let _ = std::fs::remove_dir_all(&before.dir);
}

#[gpui_kit::test]
fn a_kept_setup_program_signed_otherwise_leaves_the_checks_offer_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let before = kept_by_a_run_before(cx);
    // The release was signed again since, and the check answers with its new signature.
    let rig = next_start(cx, &before, true, SIG_LEGACY);
    let release = rig.fake.hold();
    check(cx, &rig, false);
    first_bytes(cx, &rig);
    start(cx, &rig);
    idle(cx);
    assert!(
        matches!(read(cx, &rig, Updater::install_state), Install::Downloading { .. }),
        "the download goes on"
    );
    drop(release);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    assert_eq!(offered_signature(cx, &rig).as_deref(), Some(SIG_LEGACY));
    let _ = std::fs::remove_dir_all(&before.dir);
}
