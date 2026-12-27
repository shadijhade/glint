//! Tests of Settings' About card: diagnostics, the settings file and updates.

use super::About;
use crate::components::settings::SettingsView;
use crate::components::settings::tests::{
    Fake, click, frame, go_to, has, label_of, lock, open_settings, reveal, settings, settle,
};
use crate::explorer::fake::{FakeDisk, file};
use crate::kit::prelude::*;
use crate::testing::{self, Scratch};
use crate::{explorer, persistence, state};
use glint_core::portable::testing::{as_portable, with_ignored_mark};
use glint_model::location::Location;
use glint_model::paths::into_text;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ClipboardItem, TestAppContext, VisualTestContext};
use std::sync::Arc;

fn text_of(item: Option<ClipboardItem>) -> Option<String> {
    item.and_then(|item| item.text())
}

/// Lets the notices go by themselves, as they do in the app, so one doesn't lie over what is pressed next.
fn notices_go(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(std::time::Duration::from_secs(6));
    testing::settle_notifications(cx);
}

/// The About card of a Settings opened after `testing::init`, which fills its slot.
fn about_of(view: &Entity<SettingsView>, cx: &App) -> Entity<About> {
    view.read(cx)
        .about
        .clone()
        .and_then(|about| about.downcast::<About>().ok())
        .expect("Settings has the About card")
}

#[gpui_kit::test]
fn the_settings_file_exports_everything_and_imports_the_parts_ticked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let dir = Scratch::new("settings-file");
    let path = dir.join("out.json");
    visual.update(|_, cx| {
        state::update(cx, |s| s.show_hidden = true);
        persistence::update_app(cx, |app| app.pinned.push(Location::from_path("C:\\Projects")));
    });
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-transfer-export");
    lock(&fake.picks).push_back(Some(path.display().to_string()));
    click(&mut visual, "settings-button-transfer-export");
    settle(&mut visual, |_| path.exists());
    // The export's notice lies over the row's buttons; it goes by itself, as in the app.
    notices_go(&mut visual);
    let name = fake
        .calls()
        .into_iter()
        .find(|c| c.starts_with("save_settings_file "))
        .unwrap_or_default();
    assert!(
        name.starts_with("save_settings_file Glint settings 20")
            && std::path::Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
        "{name}"
    );
    let written = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        written.contains("\"glint\": \"settings\"") && written.contains("C:\\\\Projects"),
        "{written}"
    );

    // Change things, then import: the pinned folder part only, replacing.
    visual.update(|_, cx| {
        state::update(cx, |s| s.show_hidden = false);
        persistence::update_app(cx, |app| app.pinned = vec![Location::from_path("D:\\Else")]);
    });
    lock(&fake.picks).push_back(Some(path.display().to_string()));
    reveal(&mut visual, &view, "settings-button-transfer-import");
    click(&mut visual, "settings-button-transfer-import");
    settle(&mut visual, |cx| label_of(cx, "settings-incoming").is_some());
    assert_eq!(label_of(&mut visual, "settings-incoming").as_deref(), Some("out.json"));
    // Everything in it is ticked except history and the folders Ctrl+K ranks (which it has none of).
    let transfer = visual.update(|_, cx| about_of(&view, cx).read(cx).transfer().clone());
    let ticked = visual.update(|_, cx| transfer.read(cx).ticked());
    assert!(ticked.contains(&persistence::Part::Settings) && ticked.contains(&persistence::Part::Pinned));
    // Take only the pinned folders: untick Settings.
    reveal(&mut visual, &view, "settings-part-settings");
    click(&mut visual, "settings-part-settings");
    reveal(&mut visual, &view, "settings-button-transfer-replace");
    click(&mut visual, "settings-button-transfer-replace");
    settle(&mut visual, |cx| {
        cx.update(|_, cx| persistence::app(cx).is_some_and(|a| a.pinned == vec![Location::from_path("C:\\Projects")]))
    });
    notices_go(&mut visual);
    assert!(!settings(&mut visual).show_hidden, "the Settings part wasn't ticked");
    // And a file that isn't one says so.
    let bad = dir.join("bad.json");
    std::fs::write(&bad, "{\"hello\": 1}").ok();
    lock(&fake.picks).push_back(Some(bad.display().to_string()));
    reveal(&mut visual, &view, "settings-button-transfer-import");
    click(&mut visual, "settings-button-transfer-import");
    settle(&mut visual, |_| lock(&fake.picks).is_empty());
    visual.run_until_parked();
    notices_go(&mut visual);
    // Nothing is offered from a file that isn't one.
    let offering = visual.update(|_, cx| about_of(&view, cx).read(cx).transfer().read(cx).offering());
    assert!(!offering);
    // Importing the whole thing, adding, brings the setting back.
    lock(&fake.picks).push_back(Some(path.display().to_string()));
    reveal(&mut visual, &view, "settings-button-transfer-import");
    click(&mut visual, "settings-button-transfer-import");
    settle(&mut visual, |cx| label_of(cx, "settings-incoming").is_some());
    reveal(&mut visual, &view, "settings-button-transfer-add");
    click(&mut visual, "settings-button-transfer-add");
    settle(&mut visual, |cx| settings(cx).show_hidden);
}

#[gpui_kit::test]
fn about_says_when_the_diagnostics_could_not_be_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-diagnostics");
    // The clipboard is held by another program.
    let _held = testing::held_clipboard(&mut visual, "before");
    click(&mut visual, "settings-button-about-diagnostics");
    settle(&mut visual, |cx| testing::notices(cx) > 0);
    assert!(testing::take_down_not_copied(&mut visual));
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
}

#[gpui_kit::test]
fn about_copies_diagnostics_and_closes_settings_for_the_shortcuts_sheet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-diagnostics");
    click(&mut visual, "settings-button-about-diagnostics");
    settle(&mut visual, |cx| {
        text_of(cx.update(|_, cx| cx.read_from_clipboard())).as_deref() == Some("Glint 0.10.0\nrg 14")
    });
    // Without an update model (these windows are made without the app's start-up) the check is drawn, and waits.
    assert_eq!(
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("settings-button-about-update").disabled()
        }),
        Some(true)
    );
    reveal(&mut visual, &view, "settings-button-about-shortcuts");
    click(&mut visual, "settings-button-about-shortcuts");
    visual.run_until_parked();
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "Settings goes first"));
}

/// A version's hint and its release notes are joined as the language joins facts on one line: the pseudo-language
/// marks the joint, which a hard-coded ". " left out.
#[test]
fn a_versions_hint_and_its_notes_are_joined_as_the_language_does() {
    use glint_model::i18n::{Language, speaking};
    let english = speaking(Language::En, || {
        super::with_notes("Installing it restarts the app".into(), Some("Faster search")).to_string()
    });
    assert_eq!(english, "Installing it restarts the app · Faster search");
    let pseudo = speaking(Language::Pseudo, || {
        super::with_notes("hint".into(), Some("notes")).to_string()
    });
    assert!(
        pseudo.starts_with('[') && pseudo.contains("hint") && pseudo.contains("notes"),
        "{pseudo}"
    );
    assert_eq!(super::with_notes("hint".into(), None).as_ref(), "hint");
}

/// The update model of `updater`'s tests, shared with the Settings that was already open.
fn with_updates(
    cx: &mut VisualTestContext,
    policy: crate::updater::Policy,
    current: &str,
) -> crate::updater::tests::Rig {
    cx.update(|_, cx| {
        let rig = crate::updater::tests::build_rig(cx, policy, current, false);
        crate::updater::set_shared(cx, rig.updater.clone());
        rig
    })
}

/// The hint under the row called `row` (what a screen reader reads after its name).
fn hint_of(cx: &mut VisualTestContext, row: &str) -> Option<String> {
    let id = SharedString::from(format!("settings-row-{row}"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).and_then(|e| e.description().map(str::to_string))
    })
}

#[gpui_kit::test]
fn about_checks_for_updates_and_says_how_it_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = with_updates(&mut visual, crate::updater::Policy::SelfUpdating, "0.9.5");
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-update");
    assert_eq!(hint_of(&mut visual, "Updates"), None);
    // Nothing newer: it says so, and the button is there to ask again.
    click(&mut visual, "settings-button-about-update");
    // ... and when it last looked.
    settle(&mut visual, |cx| {
        hint_of(cx, "Updates").as_deref() == Some("You have the latest version · checked just now")
    });
    assert_ne!(
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("settings-button-about-update").disabled()
        }),
        Some(true)
    );
    // Offline it says that plainly, not in the library's words.
    rig.fake.fail(crate::updater::tests::Failure::Offline);
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| {
        hint_of(cx, "Updates").as_deref() == Some("Couldn't reach GitHub to check. Are you online?")
    });
    // Any other failure is said in a whole sentence of the window's language.
    rig.fake
        .fail(crate::updater::tests::Failure::Status(reqwest::StatusCode::FORBIDDEN));
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| {
        hint_of(cx, "Updates").as_deref() == Some("Couldn't check: The server answered with status 403.")
    });
}

#[gpui_kit::test]
fn about_offers_a_newer_version_and_installs_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = with_updates(&mut visual, crate::updater::Policy::SelfUpdating, "0.9.5");
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 0.99.0 is available"));
    // The check has given way to What's new and Install, and the row says what installing does.
    assert!(label_of(&mut visual, "settings-button-about-update").is_none());
    assert_eq!(
        label_of(&mut visual, "settings-button-about-install").as_deref(),
        Some("Install")
    );
    assert!(label_of(&mut visual, "settings-button-about-whats-new").is_some());
    assert_eq!(
        hint_of(&mut visual, "Version 0.99.0 is available").as_deref(),
        Some("Installing it restarts the app")
    );
    // Install downloads, checks the signature, and (the questions answered) runs it and quits.
    click(&mut visual, "settings-button-about-install");
    settle(&mut visual, |_| *rig.quit.borrow() == 1);
}

#[gpui_kit::test]
fn about_says_plainly_when_an_update_was_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = with_updates(&mut visual, crate::updater::Policy::SelfUpdating, "0.9.5");
    // The file's signature is for another version than the feed announces.
    rig.fake.serve("1.0.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 1.0.0 is available"));
    click(&mut visual, "settings-button-about-install");
    settle(&mut visual, |cx| {
        hint_of(cx, "Version 1.0.0 is available").is_some_and(|hint| hint.starts_with("Couldn't install: "))
    });
    assert_eq!(
        hint_of(&mut visual, "Version 1.0.0 is available").as_deref(),
        Some(
            "Couldn't install: The update was signed as version 0.99.0 but announced as 1.0.0, so it wasn't \
             installed."
        )
    );
    assert_eq!(*rig.quit.borrow(), 0);
    // Install is there to try again.
    assert_eq!(
        label_of(&mut visual, "settings-button-about-install").as_deref(),
        Some("Install")
    );
}

#[gpui_kit::test]
fn about_says_an_update_came_in_by_itself_and_restarts_into_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = visual.update(|_, cx| {
        let rig = crate::updater::tests::build_auto_rig(cx, crate::updater::Policy::SelfUpdating, "0.9.5");
        crate::updater::set_shared(cx, rig.updater.clone());
        rig
    });
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    // The switch is there (on by default), under the updates row.
    assert!(
        label_of(&mut visual, "settings-switch-auto-update").is_some()
            || has(&mut visual, "Install updates automatically")
    );
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 0.99.0 is ready to install"));
    assert_eq!(
        hint_of(&mut visual, "Version 0.99.0 is ready to install").as_deref(),
        Some("It installs when you quit Glint, or restart now")
    );
    assert_eq!(
        label_of(&mut visual, "settings-button-about-install").as_deref(),
        Some("Restart now")
    );
    click(&mut visual, "settings-button-about-install");
    settle(&mut visual, |_| *rig.quit.borrow() == 1);
    // Turned off from here, the setting says so.
    click(&mut visual, "settings-switch-auto-update");
    assert!(!visual.update(|_, cx| state::settings(cx).app.auto_update));
}

/// A Glint on a stick, or with its data on a server.
#[gpui_kit::test]
fn about_says_when_updates_wait_for_a_restart_however_they_are_to_install(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = visual.update(|_, cx| {
        let rig = crate::updater::tests::build_waiting_rig(cx, "0.9.5");
        crate::updater::set_shared(cx, rig.updater.clone());
        rig
    });
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    assert_eq!(
        hint_of(&mut visual, "auto-update").as_deref(),
        Some("New versions download in the background and wait for you to restart Glint")
    );
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 0.99.0 is ready to install"));
    assert_eq!(
        hint_of(&mut visual, "Version 0.99.0 is ready to install").as_deref(),
        Some("Restart Glint to install it")
    );
}

#[gpui_kit::test]
fn an_update_says_what_it_waits_for_to_install(cx: &mut TestAppContext) {
    use crate::updater::{Install, Policy, Waits};
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = with_updates(&mut visual, Policy::SelfUpdating, "0.9.5");
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 0.99.0 is available"));
    let available = visual
        .update(|_, cx| rig.updater.read(cx).available().cloned())
        .expect("0.99.0 is offered");
    let hint = |install: &Install, quiet: bool, waits: Option<Waits>| {
        super::install_words(&available, Policy::SelfUpdating, install, quiet, waits)
            .1
            .to_string()
    };
    // In and checked: quitting Glint installs it only where updates install by themselves.
    assert_eq!(
        hint(&Install::Ready, false, Some(Waits::Quit)),
        "It installs when you quit Glint, or restart now"
    );
    assert_eq!(
        hint(&Install::Ready, false, Some(Waits::Restart)),
        "Restart Glint to install it"
    );
    // Its last install didn't take, so it doesn't install by itself again.
    assert_eq!(
        hint(&Install::Ready, false, Some(Waits::Retry)),
        "It didn't install last time. Restart now to try again"
    );
    // Coming in by itself, it says the same of quitting.
    let coming = Install::Downloading {
        received: 1,
        total: Some(4),
    };
    assert_eq!(
        hint(&coming, true, Some(Waits::Quit)),
        "It installs when you quit Glint"
    );
    assert_eq!(
        hint(&coming, true, Some(Waits::Retry)),
        "Installing it restarts the app"
    );
}

#[gpui_kit::test]
fn about_offers_a_scoop_copy_its_update_through_scoop(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = visual.update(|_, cx| {
        let rig = crate::updater::tests::build_auto_rig(cx, crate::updater::Policy::Scoop, "0.9.5");
        crate::updater::set_shared(cx, rig.updater.clone());
        rig
    });
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 0.99.0 is available"));
    assert_eq!(
        hint_of(&mut visual, "Version 0.99.0 is available").as_deref(),
        Some("Glint updates through Scoop, then starts again")
    );
    assert_eq!(
        label_of(&mut visual, "settings-button-about-install").as_deref(),
        Some("Update")
    );
    click(&mut visual, "settings-button-about-install");
    settle(&mut visual, |_| *rig.quit.borrow() == 1);
}

/// About in a copy that never updates itself: the reason, and no check.
fn about_without_updates(cx: &mut TestAppContext, policy: crate::updater::Policy, hint: &str) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let rig = with_updates(&mut visual, policy, "0.9.5");
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    frame(&mut visual);
    assert_eq!(hint_of(&mut visual, "Updates").as_deref(), Some(hint));
    assert!(label_of(&mut visual, "settings-button-about-update").is_none());
    assert_eq!(rig.fake.asked(), Vec::<String>::new());
}

#[gpui_kit::test]
fn about_has_no_check_in_the_stores_copy(cx: &mut TestAppContext) {
    about_without_updates(
        cx,
        crate::updater::Policy::Store,
        "The Microsoft Store keeps Glint up to date",
    );
}

#[gpui_kit::test]
fn about_has_no_check_in_a_debug_build(cx: &mut TestAppContext) {
    about_without_updates(cx, crate::updater::Policy::Off, "Updates are off in a debug build");
}

/// The first question of issue #82: where the settings are. The row says so, and opens the folder in a tab of its own.
#[gpui_kit::test]
fn about_says_where_the_settings_are_and_opens_the_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = as_portable(r"E:\Glint");
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![]);
    disk.folder(r"E:\Glint\data", vec![file(r"E:\Glint\data", "state.json", 5, 5)]);
    let opened = visual.update(|_, cx| {
        explorer::init_with(cx, disk.source());
        explorer::explorer(cx).update(cx, |e, cx| e.init_explorer(Vec::new(), cx))
    });
    visual.foreground_executor().block_test(opened);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-folder");
    assert_eq!(
        hint_of(&mut visual, "Data folder").as_deref(),
        Some(concat!(
            r"E:\Glint\data",
            "\n",
            "A portable Glint keeps everything here. To back it up or take it along, copy the folder Glint is in"
        ))
    );
    let before = visual.update(|_, cx| explorer::explorer(cx).read(cx).tabs().count());
    click(&mut visual, "settings-button-about-folder");
    visual.run_until_parked();
    let (shown, tabs) = visual.update(|window, cx| {
        assert!(!window.has_active_dialog(cx), "Settings goes first");
        let explorer = explorer::explorer(cx).read(cx);
        (explorer.current_location().text().into_owned(), explorer.tabs().count())
    });
    assert_eq!((shown.as_str(), tabs), (r"E:\Glint\data", before + 1));
}

/// A portable copy in a folder that can't be written keeps nothing there, and may not have been able to make it.
#[gpui_kit::test]
fn about_promises_nothing_where_nothing_can_be_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = as_portable(r"E:\Glint");
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![]);
    disk.folder(r"E:\Glint", vec![file(r"E:\Glint", "Glint.exe", 5, 5)]);
    let opened = visual.update(|_, cx| {
        persistence::init_unsaved(cx, &[persistence::Unsaved::ReadOnly]);
        explorer::init_with(cx, disk.source());
        explorer::explorer(cx).update(cx, |e, cx| e.init_explorer(Vec::new(), cx))
    });
    visual.foreground_executor().block_test(opened);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-folder");
    assert_eq!(
        hint_of(&mut visual, "Data folder").as_deref(),
        Some("E:\\Glint\\data\nChanges won't be saved")
    );
    click(&mut visual, "settings-button-about-folder");
    visual.run_until_parked();
    let shown = visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        explorer.current_location().text().into_owned()
    });
    assert_eq!(shown, r"E:\Glint");
}

/// The mark beside a copy that an installer looks after changes nothing, and that is said where its settings are.
#[gpui_kit::test]
fn about_says_when_the_portable_mark_does_not_count(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "about");
    let folder = glint_core::host::PathResolver.app_data_dir().expect("a data folder");
    let folder = into_text(folder);
    assert_eq!(hint_of(&mut visual, "Data folder").as_deref(), Some(folder.as_str()));
    let _pretended = with_ignored_mark();
    let hint = hint_of(&mut visual, "Data folder").unwrap_or_default();
    assert!(
        hint.starts_with(&folder) && hint.contains("doesn't count"),
        "the same folder, and why: {hint}"
    );
}

/// GitHub's own answer names no setup program, which could update it.
#[gpui_kit::test]
fn a_portable_copy_is_updated_by_hand_where_no_setup_program_is_known(cx: &mut TestAppContext) {
    use crate::updater::{Install, Policy};
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = with_updates(&mut visual, Policy::SelfUpdating, "0.9.5");
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 0.99.0 is available"));
    let available = visual
        .update(|_, cx| rig.updater.read(cx).available().cloned())
        .expect("0.99.0 is offered");
    let words = || {
        let (_, hint, button) = super::install_words(&available, Policy::LinkOnly, &Install::None, false, None);
        (hint.to_string(), button.to_string())
    };
    assert_eq!(
        words(),
        ("Download the installer from GitHub".into(), "Download".into()),
        "a copy that was only unpacked"
    );
    let _pretended = as_portable(r"E:\Glint");
    assert_eq!(
        words(),
        (
            "Get Glint-portable.zip, quit Glint, and unpack the zip over Glint's folder".into(),
            "Download".into()
        )
    );
}

#[gpui_kit::test]
fn about_updates_row_mirrors_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let rig = with_updates(&mut visual, crate::updater::Policy::SelfUpdating, "0.9.5");
    rig.fake.serve("0.99.0", crate::updater::tests::SIG_GOOD);
    go_to(&mut visual, "about");
    reveal(&mut visual, &view, "settings-button-about-update");
    click(&mut visual, "settings-button-about-update");
    settle(&mut visual, |cx| has(cx, "Version 0.99.0 is available"));
    reveal(&mut visual, &view, "settings-button-about-install");
    let place = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find("settings-row-Version 0.99.0 is available").bounds();
            let button = window.find("settings-button-about-install").bounds();
            (row.center().x, button.center().x)
        })
    };
    let (row, button) = place(&mut visual);
    assert!(button > row, "left to right: Install is at the end, on the right");
    testing::set_rtl(true);
    visual.update(|_, cx| cx.refresh_windows());
    visual.run_until_parked();
    reveal(&mut visual, &view, "settings-button-about-install");
    let (row, button) = place(&mut visual);
    assert!(button < row, "mirrored: Install is at the end, on the left");
    assert!(label_of(&mut visual, "settings-button-about-install").is_some());
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_logo_decodes_to_a_square_picture(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let drawn = super::logo()
            .to_image_data(cx.svg_renderer())
            .expect("the logo decodes");
        let size = drawn.size(0);
        assert_eq!((size.width.0, size.height.0), (256, 256));
        // The same picture every time: made once.
        assert!(Arc::ptr_eq(&super::logo(), &super::logo()));
    });
}
