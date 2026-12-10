#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::*;
use crate::testing;
use crate::updater::tests::{
    Rig, SIG_GOOD, Setup, check, idle, install, lock, read, rig, rig_with, runs, scoop_copy, settle, start, temp_dir,
    turn_clock,
};

fn job_of(rig: &Rig, name: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(rig.dir.join("work").join(name)).expect("the helper's job");
    serde_json::from_str(&text).expect("json")
}

#[gpui_kit::test]
fn a_scoop_copy_hands_its_update_to_scoop_and_starts_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = temp_dir("scoop-copy");
    let rig = rig_with(
        cx,
        Setup {
            scoop: Some(scoop_copy(&dir, "0.9.5")),
            dir: Some(dir),
            ..Setup::new(Policy::Scoop, "0.9.5")
        },
    );
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Scoop }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    assert!(read(cx, &rig, |u| u.available().is_some_and(|a| a.installer.is_none())));
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(*rig.asked.borrow(), 1, "the questions before quitting first");
    assert_eq!(rig.fake.downloads(), 0, "Scoop downloads it");
    let spawned = lock(&rig.recorded.spawned).clone();
    assert_eq!(spawned.len(), 1);
    let (program, args, cwd) = &spawned[0];
    assert!(
        program.to_string_lossy().to_lowercase().ends_with("powershell.exe"),
        "{}",
        program.display()
    );
    assert_eq!(
        cwd,
        &rig.dir.join("work"),
        "never in Scoop's folder, which Scoop replaces"
    );
    assert_eq!(
        args.last().map(String::as_str),
        Some(rig.dir.join("work").join(scoop::JOB).to_str().unwrap())
    );
    let job = job_of(&rig, scoop::JOB);
    assert_eq!(job["target"], "0.99.0");
    assert_eq!(job["waitFor"], 4242);
    assert_eq!(job["app"], "glint");
    assert_eq!(
        job["relaunch"].as_str(),
        Some(rig.dir.join(r"scoop\apps\glint\current\Glint.exe").to_str().unwrap())
    );
    assert_eq!(job["relaunchArgs"], serde_json::json!([]));
    assert!(rig.dir.join("work").join(scoop::SCRIPT_NAME).exists());
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_scoop_copy_updates_through_scoop_on_the_way_out_and_says_when_it_did_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = temp_dir("scoop-quit");
    let setup = Setup {
        scoop: Some(scoop_copy(&dir, "0.9.5")),
        dir: Some(dir.clone()),
        ..Setup::new(Policy::Scoop, "0.9.5").auto()
    };
    let rig = rig_with(cx, setup.clone());
    rig.fake.serve("0.99.0", SIG_GOOD);
    check(cx, &rig, false);
    assert!(cx.update(|cx| rig.updater.update(cx, |u, _| u.install_on_quit())));
    let job = job_of(&rig, scoop::JOB);
    assert_eq!((job["waitFor"].as_u64(), job["relaunch"].is_null()), (Some(4242), true));
    // Scoop didn't manage (the helper wrote why); the next start says so, once.
    std::fs::write(
        dir.join("work").join(scoop::RESULT),
        "\u{feff}{\"target\":\"0.99.0\",\"before\":\"0.9.5\",\"after\":\"0.9.5\",\"ok\":false,\
             \"message\":\"Updating 'glint'\\nERROR The following instances of \\\"glint\\\" are still running.\"}",
    )
    .unwrap();
    let again = rig_with(cx, setup);
    start(cx, &again);
    settle(cx, |_| !again.events.borrow().is_empty());
    assert!(
        matches!(
            again.events.borrow().first(),
            Some(UpdaterEvent::Failed { error, url })
                if matches!(&**error, InstallError::Scoop { said: Some(said) } if said.starts_with("ERROR"))
                    && error.to_string().starts_with("Scoop didn't update Glint: ERROR")
                    && url.ends_with("/tag/v0.99.0")
        ),
        "{:?}",
        again.events.borrow()
    );
    assert!(!dir.join("work").join(scoop::RESULT).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn a_scoop_copy_beside_the_setups_copy_is_brought_along(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = temp_dir("sibling");
    let setup = Setup {
        sibling: Some(scoop_copy(&dir, "0.12.0")),
        dir: Some(dir.clone()),
        ..Setup::new(Policy::SelfUpdating, "0.13.1").auto()
    };
    let spawns = |rig: &Rig| lock(&rig.recorded.spawned).len();
    let rig = rig_with(cx, setup.clone());
    start(cx, &rig);
    settle(cx, |_| spawns(&rig) == 1);
    let job = job_of(&rig, scoop::SIBLING_JOB);
    assert_eq!(job["target"], "0.13.1");
    assert_eq!(
        (job["waitFor"].as_u64(), job["relaunch"].is_null()),
        (Some(0), true),
        "nothing waits, nothing starts"
    );
    settle(cx, |_| {
        std::fs::read_to_string(dir.join("updater.json")).is_ok_and(|t| t.contains("siblingTried"))
    });
    // Not at every start: again after a while, if Scoop's copy is still behind.
    let again = rig_with(cx, setup.clone());
    start(cx, &again);
    idle(cx);
    assert_eq!(spawns(&again), 0);
    turn_clock(SIBLING_AGAIN);
    let later = rig_with(cx, setup.clone());
    start(cx, &later);
    settle(cx, |_| spawns(&later) == 1);
    // In step already, or automatic updates off: left alone.
    for setup in [
        Setup {
            sibling: Some(scoop_copy(&dir, "0.13.1")),
            ..setup.clone()
        },
        Setup {
            auto: false,
            ..setup.clone()
        },
    ] {
        turn_clock(SIBLING_AGAIN);
        let rig = rig_with(cx, setup);
        start(cx, &rig);
        idle(cx);
        assert_eq!(spawns(&rig), 0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn an_install_that_did_not_take_waits_for_restart_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig_with(
        cx,
        Setup {
            in_tray: true,
            ..Setup::new(Policy::SelfUpdating, "0.9.5").auto()
        },
    );
    // The last run started the setup program for 0.99.0, and 0.9.5 is still what runs.
    std::fs::write(
        rig.dir.join("updater.json"),
        r#"{"lastVersion":"0.9.5","installing":"0.99.0"}"#,
    )
    .expect("write");
    rig.fake.serve("0.99.0", SIG_GOOD);
    turn_clock(SETTLE);
    start(cx, &rig);
    settle(cx, |cx| read(cx, &rig, |u| u.install_state() == Install::Ready));
    idle(cx);
    assert!(runs(&rig).is_empty(), "not again unseen, in the tray");
    assert!(
        !cx.update(|cx| rig.updater.update(cx, |u, _| u.install_on_quit())),
        "nor on the way out"
    );
    // The notice says so, rather than that it installs when Glint quits.
    assert!(
        rig.events
            .borrow()
            .iter()
            .any(|e| matches!(e, UpdaterEvent::Ready { version, waits: Some(Waits::Retry) } if version == "0.99.0")),
        "{:?}",
        rig.events.borrow()
    );
    assert_eq!(read(cx, &rig, Updater::waits), Some(Waits::Retry));
    // Restart now still installs it, with the setup program's progress (and its errors) showing.
    install(cx, &rig);
    settle(cx, |_| *rig.quit.borrow() == 1);
    assert_eq!(runs(&rig)[0].1, "/P /UPDATE /R /ARGS");
    let marks = std::fs::read_to_string(rig.dir.join("updater.json")).unwrap_or_default();
    assert!(marks.contains("\"installing\": \"0.99.0\""), "{marks}");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_update_through_scoop_held_back_after_a_start_in_the_tray_is_told_when_the_window_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = temp_dir("scoop-tray");
    let rig = rig_with(
        cx,
        Setup {
            scoop: Some(scoop_copy(&dir, "0.9.5")),
            dir: Some(dir),
            in_tray: true,
            ..Setup::new(Policy::Scoop, "0.9.5").auto()
        },
    );
    rig.fake.serve("0.99.0", SIG_GOOD);
    // Found within start-up's first seconds: it goes to Scoop once start-up settles, and nothing is said.
    check(cx, &rig, false);
    idle(cx);
    assert!(rig.events.borrow().is_empty(), "{:?}", rig.events.borrow());
    cx.update(|cx| rig.updater.update(cx, Updater::window_shown));
    assert!(
        matches!(
            rig.events.borrow().as_slice(),
            [UpdaterEvent::Found { version, offer: Offer::Scoop }] if version == "0.99.0"
        ),
        "{:?}",
        rig.events.borrow()
    );
    turn_clock(SETTLE);
    cx.executor().advance_clock(SETTLE);
    idle(cx);
    assert!(lock(&rig.recorded.spawned).is_empty(), "someone is looking");
    assert_eq!(rig.events.borrow().len(), 1, "said once");
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn an_install_that_took_is_forgotten(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx, Policy::SelfUpdating, "0.99.0", false);
    std::fs::write(
        rig.dir.join("updater.json"),
        r#"{"lastVersion":"0.9.5","installing":"0.99.0"}"#,
    )
    .expect("write");
    start(cx, &rig);
    settle(cx, |_| {
        std::fs::read_to_string(rig.dir.join("updater.json")).is_ok_and(|t| !t.contains("installing"))
    });
    assert!(
        rig.events
            .borrow()
            .iter()
            .any(|e| matches!(e, UpdaterEvent::Updated { version } if version == "0.99.0"))
    );
    let _ = std::fs::remove_dir_all(&rig.dir);
}

#[gpui_kit::test]
fn a_failed_update_through_scoop_is_told_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = temp_dir("scoop-told");
    let setup = Setup {
        scoop: Some(scoop_copy(&dir, "0.9.5")),
        dir: Some(dir.clone()),
        ..Setup::new(Policy::Scoop, "0.9.5")
    };
    let result =
        r#"{"target":"0.99.0","before":"0.9.5","after":"0.9.5","ok":false,"message":"glint: 0.9.5 (latest version)"}"#;
    let failures = |rig: &Rig| {
        rig.events
            .borrow()
            .iter()
            .filter(|e| matches!(e, UpdaterEvent::Failed { .. }))
            .count()
    };
    std::fs::create_dir_all(dir.join("work")).unwrap();
    std::fs::write(dir.join("work").join(scoop::RESULT), result).unwrap();
    let first = rig_with(cx, setup.clone());
    start(cx, &first);
    settle(cx, |_| failures(&first) == 1);
    settle(cx, |_| {
        std::fs::read_to_string(dir.join("updater.json")).is_ok_and(|t| t.contains("scoopTold"))
    });
    // The same failure again (the bucket still lags): not said at every start.
    std::fs::write(dir.join("work").join(scoop::RESULT), result).unwrap();
    let again = rig_with(cx, setup);
    start(cx, &again);
    settle(cx, |cx| {
        read(cx, &again, |u| {
            !matches!(u.status(), Status::Checking) && u.last_checked().is_some()
        })
    });
    idle(cx);
    assert_eq!(failures(&again), 0);
    let _ = std::fs::remove_dir_all(&dir);
}
