//! Tests of the sections that talk to the PC through the backend: instant search, tools and File Explorer's
//! switches.

use super::backend::{IndexState, Origin, Volume};
use super::everything::{EverythingCard, hint};
use super::instant::{describe_volume, state_hint};
use super::tests::*;
use super::*;
use crate::components::status_bar::index::{self, Index, IndexError, IndexModel};
use crate::core_bridge::CallError;
use crate::{plugins, testing};
use glint_core::everything::{Failure, Info, State};
use glint_core::index::VolumeState;
use glint_core::tools::ENGINE;
use glint_core::verbs::Entries;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[gpui_kit::test]
fn instant_search_turns_on_says_so_and_turns_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    // Off: it offers to turn on, and says what it is.
    assert!(has(&mut visual, "Index file names and folder sizes"));
    assert!(!has(&mut visual, "On"));
    click(&mut visual, "settings-button-instant-on");
    settle(&mut visual, |_| fake.calls().contains(&"index_enable".to_string()));
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    settle(&mut visual, |cx| {
        cx.update(|_, cx| instant.read(cx).info().is_some_and(|i| i.state == IndexState::On))
    });
    // On: the title says so, with a line for the drive, and the button offering to turn it on has gone.
    assert!(has(&mut visual, "On"));
    let described = visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .find("settings-instant-search-state")
            .description()
            .map(str::to_string)
    });
    assert_eq!(described.as_deref(), Some("C: 1,000 items"));
    assert!(label_of(&mut visual, "settings-button-instant-on").is_none());
    // Turning it off asks the service again and goes back to offering.
    click(&mut visual, "settings-button-instant-off");
    settle(&mut visual, |_| fake.calls().contains(&"index_disable".to_string()));
    settle(&mut visual, |cx| label_of(cx, "settings-button-instant-on").is_some());
    assert!(has(&mut visual, "Index file names and folder sizes"));
}

#[gpui_kit::test]
fn instant_search_failing_to_start_keeps_offering_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    *lock(&fake.fail_next) = Some(IndexError::Failed("access denied".into()));
    click(&mut visual, "settings-button-instant-on");
    settle(&mut visual, |_| fake.calls().contains(&"index_enable".to_string()));
    // The reason is said in a notice, and the service stays off, with the spinner gone.
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    settle(&mut visual, |cx| !cx.update(|_, cx| instant.read(cx).working(cx)));
    assert_eq!(
        visual.update(|_, cx| instant.read(cx).info().map(|i| i.state)),
        Some(IndexState::Off)
    );
    // A declined approval prompt says nothing at all.
    *lock(&fake.fail_next) = Some(IndexError::Cancelled);
    click(&mut visual, "settings-button-instant-on");
    settle(&mut visual, |_| {
        fake.calls().iter().filter(|c| *c == "index_enable").count() == 2
    });
    settle(&mut visual, |cx| !cx.update(|_, cx| instant.read(cx).working(cx)));
}

#[gpui_kit::test]
fn instant_search_that_stays_on_says_why_unless_the_prompt_was_declined(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    lock(&fake.index).state = IndexState::On;
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    for (error, notices) in [
        (CallError::Cancelled, 0),
        (CallError::Failed("access denied".into()), 1),
    ] {
        *lock(&fake.fail_disable) = Some(error);
        click(&mut visual, "settings-button-instant-off");
        settle(&mut visual, |cx| {
            lock(&fake.fail_disable).is_none() && !cx.update(|_, cx| instant.read(cx).working(cx))
        });
        assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), notices);
        assert_eq!(
            visual.update(|_, cx| instant.read(cx).info().map(|i| i.state)),
            Some(IndexState::On)
        );
    }
}

/// A portable copy uses the service of an installed Glint: the page and the overview say how that does, and have no
/// button that changes it.
#[gpui_kit::test]
fn a_portable_copy_shows_instant_search_without_a_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let buttons = ["overview-index", "instant-on", "instant-off"].map(|slot| format!("settings-button-{slot}"));
    for (state, title) in [
        (IndexState::Off, "Index file names and folder sizes"),
        (IndexState::Stopped, "Index file names and folder sizes"),
        (IndexState::NoAccess, "Index file names and folder sizes"),
        (IndexState::On, "On"),
    ] {
        let fake = Arc::new(Fake::new());
        {
            let mut index = lock(&fake.index);
            index.state = state;
            index.version = Some("0.1.0".into());
        }
        let (mut visual, view) = open_settings(cx, &fake, None);
        let instant = visual.update(|_, cx| view.read(cx).instant.clone());
        settle(&mut visual, |cx| {
            cx.update(|_, cx| instant.read(cx).info().is_some_and(|i| i.state == state))
        });
        for button in &buttons {
            assert_eq!(label_of(&mut visual, button), None, "{state:?} in the overview");
        }
        go_to(&mut visual, "instant-search");
        // An older service has an update ready, which the installed Glint sees to.
        assert!(has(&mut visual, title), "{state:?}");
        for button in &buttons {
            assert_eq!(label_of(&mut visual, button), None, "{state:?}");
        }
    }
}

/// Where no installed Glint turned it on, a portable copy can, and the page says when the service goes again.
#[gpui_kit::test]
fn a_portable_copy_turns_instant_search_on_where_no_installed_glint_did(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let _alone = glint_core::index::testing::without_an_installed_glint();
    let fake = Arc::new(Fake::new());
    lock(&fake.index).state = IndexState::Off;
    let (mut visual, view) = open_settings(cx, &fake, None);
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    settle(&mut visual, |cx| cx.update(|_, cx| instant.read(cx).info().is_some()));
    go_to(&mut visual, "instant-search");
    assert_eq!(
        label_of(&mut visual, "settings-button-instant-on").as_deref(),
        Some("Turn on")
    );
    let said = visual.update(|_, cx| instant.read(cx).explanation());
    assert!(
        said.contains("It removes itself a few hours after that folder is deleted"),
        "{said}"
    );
}

/// The page tells a portable copy's person who can turn the service on, as nothing there can.
#[test]
fn a_portable_copy_names_the_installed_glint_for_what_it_cannot_do() {
    let said = |state| state_hint(state, &[], None).to_string();
    let theirs = [IndexState::Stopped, IndexState::NoAccess];
    for state in theirs {
        assert!(!said(state).contains("An installed Glint"), "{state:?}");
    }
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    for state in theirs {
        assert!(said(state).contains("An installed Glint can"), "{state:?}");
    }
}

/// While a turn from another view (the status bar, This PC, the offer) is under way the card starts none, and it
/// shows how the turn went once it ends.
#[gpui_kit::test]
fn a_turn_from_another_view_is_waited_for_and_heard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    // The other view's turn waits for Windows' approval until the test lets it end. Both views ask the same service.
    let (release, held) = async_channel::bounded::<()>(1);
    let service = fake.clone();
    let now = move || Index {
        state: lock(&service.index).state,
        version: None,
        volumes: Vec::new(),
        error: None,
    };
    let answer = now.clone();
    let source = index::Source {
        status: Arc::new(move || {
            let now = now();
            Box::pin(async move { Ok(now) })
        }),
        enable: Arc::new(move || {
            let (held, answer) = (held.clone(), answer.clone());
            Box::pin(async move {
                held.recv().await.map_err(|_| IndexError::Cancelled)?;
                Ok(answer())
            })
        }),
    };
    let turned = visual.update(|_, cx| {
        index::init_with(cx, source);
        index::shared_model(cx).update(cx, IndexModel::enable)
    });
    assert!(turned.is_some());
    let instant = visual.update(|_, cx| view.read(cx).instant.clone());
    assert!(visual.update(|_, cx| instant.read(cx).working(cx)));
    click(&mut visual, "settings-button-instant-on");
    visual.run_until_parked();
    assert!(!fake.calls().contains(&"index_enable".to_string()));
    // The other view's turn put the service on.
    lock(&fake.index).state = IndexState::On;
    release.try_send(()).unwrap();
    settle(&mut visual, |cx| {
        cx.update(|_, cx| instant.read(cx).info().is_some_and(|i| i.state == IndexState::On))
    });
    assert!(!visual.update(|_, cx| instant.read(cx).working(cx)));
}

#[gpui_kit::test]
fn a_tool_installs_from_its_row_and_is_ready_after(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "tools");
    click(&mut visual, "settings-button-tool-jaq-install");
    settle(&mut visual, |_| fake.calls().contains(&"tool_install jaq".to_string()));
    settle(&mut visual, |cx| {
        label_of(cx, "settings-button-tool-jaq-install").is_none()
    });
}

/// The plugins hear of it when what runs them goes, and when it comes.
#[gpui_kit::test]
fn what_runs_plugins_goes_and_comes_in_its_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    lock(&fake.tools).push(tool(ENGINE.id, ENGINE.name, Some(Origin::Downloaded)));
    let (mut visual, view) = open_settings(cx, &fake, None);
    let count = r#"{"main": "main.js", "commands": [{"label": "Count", "call": "count"}]}"#;
    let there = plugins::fake::fake(&[("count", count)]);
    visual.update(|_, cx| there.install(cx));
    let lacks_engine =
        |visual: &mut VisualTestContext| visual.update(|_, cx| plugins::known(cx).read(cx).lacks_engine());
    go_to(&mut visual, "tools");
    assert!(!lacks_engine(&mut visual));
    there.has_engine.store(false, Ordering::Relaxed);
    let tools = visual.update(|_, cx| view.read(cx).tools.clone());
    visual.update(|window, cx| tools.update(cx, |tools, cx| tools.remove(ENGINE.id.into(), window, cx)));
    settle(&mut visual, lacks_engine);
    there.has_engine.store(true, Ordering::Relaxed);
    visual.update(|window, cx| tools.update(cx, |tools, cx| tools.install(ENGINE.id.into(), window, cx)));
    settle(&mut visual, |visual| !lacks_engine(visual));
}

#[gpui_kit::test]
fn file_explorer_switches_change_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-switch-file-explorer-menu");
    click(&mut visual, "settings-switch-file-explorer-menu");
    settle(&mut visual, |_| {
        fake.calls().contains(&"set_explorer_integration [menu]".to_string())
    });
    // "By default" turns the menu on with it.
    reveal(&mut visual, &view, "settings-switch-file-explorer-default");
    click(&mut visual, "settings-switch-file-explorer-default");
    settle(&mut visual, |_| {
        fake.calls()
            .contains(&"set_explorer_integration [menu default]".to_string())
    });
    // The menu's row says that the others go off with it, and they do. No switch moves away from under the pointer.
    let flags = |visual: &mut VisualTestContext| view.read_with(visual, |view, cx| view.integration.read(cx).flags());
    let with_default = Entries {
        menu: true,
        by_default: true,
        ..Entries::default()
    };
    settle(&mut visual, |visual| flags(visual) == (true, with_default));
    // What programs open is asked for by itself, and goes off with the default.
    reveal(&mut visual, &view, "settings-switch-file-explorer-open");
    click(&mut visual, "settings-switch-file-explorer-open");
    settle(&mut visual, |visual| {
        flags(visual)
            == (
                true,
                Entries {
                    open: true,
                    ..with_default
                },
            )
    });
    click(&mut visual, "settings-switch-file-explorer-default");
    settle(&mut visual, |visual| {
        flags(visual)
            == (
                true,
                Entries {
                    by_default: false,
                    ..with_default
                },
            )
    });
    click(&mut visual, "settings-switch-file-explorer-open");
    settle(&mut visual, |visual| {
        flags(visual)
            == (
                true,
                Entries {
                    open: true,
                    ..with_default
                },
            )
    });
    assert_hint_says(&mut visual, "settings-row-file-explorer-menu", "go off with it");
    let by_default = testing::by_id(&mut visual, "settings-switch-file-explorer-default").bounds();
    click(&mut visual, "settings-switch-file-explorer-menu");
    settle(&mut visual, |visual| flags(visual) == (true, Entries::default()));
    let now = testing::by_id(&mut visual, "settings-switch-file-explorer-default").bounds();
    assert_eq!(now, by_default);
}

/// Checks that a screen reader hears `words` in the hint of the switch in `row`.
fn assert_hint_says(visual: &mut VisualTestContext, row: &'static str, words: &str) {
    let row = testing::by_id(visual, row);
    let hint = row.description().unwrap_or_default();
    assert!(hint.contains(words), "{hint}");
}

/// One switch has Glint wherever File Explorer would be, and there from sign-in on. Turned off, File Explorer is back, and
/// Glint stays in the tray and on File Explorer's menu. The switch stays under the pointer.
#[gpui_kit::test]
fn one_switch_makes_glint_the_main_explorer_and_gives_the_place_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "file-explorer");
    let is_main = |visual: &mut VisualTestContext| {
        view.read_with(visual, |view, cx| view.is_main_explorer(state::settings(cx), cx))
    };
    assert!(!is_main(&mut visual));
    reveal(&mut visual, &view, "settings-switch-main-explorer");
    assert_hint_says(&mut visual, "settings-row-main-explorer", "leaves Glint in the tray");
    let place = testing::by_id(&mut visual, "settings-switch-main-explorer").bounds();
    click(&mut visual, "settings-switch-main-explorer");
    settle(&mut visual, |_| {
        fake.calls()
            .contains(&"set_explorer_integration [menu default win+e]".to_string())
    });
    settle(&mut visual, is_main);
    let now = settings(&mut visual);
    assert!(now.file_dialogs.on && now.startup.keep_in_tray && now.startup.start_with_windows);
    click(&mut visual, "settings-switch-main-explorer");
    settle(&mut visual, |_| {
        fake.calls().contains(&"set_explorer_integration [menu]".to_string())
    });
    settle(&mut visual, |visual| !is_main(visual));
    let now = settings(&mut visual);
    assert!(!now.file_dialogs.on);
    assert!(now.startup.keep_in_tray, "it stays in the tray");
    let now = testing::by_id(&mut visual, "settings-switch-main-explorer").bounds();
    assert_eq!(now, place);
}

/// It is said by the switch for all of them, which also a screen reader hears.
#[gpui_kit::test]
fn a_portable_copy_says_that_file_explorer_has_its_place_back_when_it_quits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "file-explorer");
    let hint = |visual: &mut VisualTestContext| {
        reveal(visual, &view, "settings-switch-main-explorer");
        let row = testing::by_id(visual, "settings-row-main-explorer");
        row.description().unwrap_or_default().to_owned()
    };
    assert!(!hint(&mut visual).contains("quits"));
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    visual.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
    assert!(hint(&mut visual).contains("File Explorer has everything back when it quits"));
}

#[gpui_kit::test]
fn the_icons_settings_draws_are_in_the_embedded_assets(_cx: &mut TestAppContext) {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::Archive,
        IconName::Binary,
        IconName::ClipboardCopy,
        IconName::Cloud,
        IconName::Copy,
        IconName::Download,
        IconName::ExternalLink,
        IconName::FileDown,
        IconName::FileUp,
        IconName::Folder,
        IconName::Heart,
        IconName::Image,
        IconName::Keyboard,
        IconName::Lock,
        IconName::LockOpen,
        IconName::LogOut,
        IconName::Plus,
        IconName::RefreshCw,
        IconName::RotateCcw,
        IconName::ShieldCheck,
        IconName::Sparkles,
        IconName::Type,
        IconName::WandSparkles,
        IconName::X,
        IconName::Zap,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// An Everything as it is once it has read its index.
fn everything() -> Info {
    Info {
        state: State::Ready,
        version: Some("1.5.0.1423".into()),
        program: Some(r"C:\Everything\Everything.exe".into()),
        drives: vec!["C:".into(), "D:".into()],
        knows_sizes: true,
    }
}

#[gpui_kit::test]
fn everything_is_offered_while_one_runs_and_stays_once_it_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "instant-search");
    assert!(!has(&mut visual, "Search with Everything"), "there is none");
    *lock(&fake.everything) = everything;
    visual.update(|window, _| window.activate_window());
    let card = visual.update(|_, cx| view.read(cx).everything.clone());
    settle(&mut visual, |cx| cx.update(|_, cx| card.read(cx).is_offered(cx)));
    let line = |visual: &mut VisualTestContext| {
        frame(visual);
        testing::by_id(visual, "settings-switch-ask-everything")
            .label()
            .map(str::to_owned)
    };
    assert_eq!(line(&mut visual).as_deref(), Some("Search with Everything"));
    assert!(!settings(&mut visual).instant.everything, "off at first");
    click(&mut visual, "settings-switch-ask-everything");
    assert!(settings(&mut visual).instant.everything);
    // It is closed, and the switch is still there to turn it off.
    *lock(&fake.everything) = Info::default;
    visual.update(|_, cx| card.update(cx, EverythingCard::refresh));
    visual.run_until_parked();
    assert!(has(&mut visual, "Search with Everything"));
    click(&mut visual, "settings-switch-ask-everything");
    assert!(!has(&mut visual, "Search with Everything"));
}

#[test]
fn the_line_under_everything_says_where_names_and_sizes_come_from() {
    let said = |info: &Info, is_on| hint(info, is_on).to_string();
    let mut info = everything();
    assert!(said(&info, false).contains("1.5.0.1423 is running"));
    assert_eq!(
        said(&info, true),
        "Names and folder sizes on C:, D: come from Everything 1.5.0.1423"
    );
    info.knows_sizes = false;
    assert!(said(&info, true).starts_with("Names on C:, D: come from Everything 1.5.0.1423."));
    info.drives.clear();
    assert!(said(&info, true).contains("knows none"));
    for (state, words) in [
        (State::Away, "isn't running"),
        (State::TooOld, "is older"),
        (State::Reading, "still reads its index"),
        (State::Failed(Failure::Silent), "can't be asked: it doesn't answer."),
    ] {
        info.state = state;
        assert!(said(&info, true).contains(words), "{info:?}");
    }
}

/// A drive's line counts its items in the forms the interface's language has for a count, such as Arabic's for two,
/// and the drives' lines are set apart by the separator the language words, not by one written in the code.
#[test]
fn the_drives_lines_count_in_the_languages_forms_and_are_set_apart_by_its_separator() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let ready = |drive: &str, files| Volume {
        drive: drive.into(),
        state: VolumeState::Ready,
        files,
        ..Volume::default()
    };
    let (said, two) = speaking(Language::Ar, || (describe_volume(&ready("C:", 2)), plural(2, "item")));
    // The line is read from the right though it begins with the drive, whose letter keeps its colon after it.
    assert_eq!(said, format!("\u{200F}C:\u{200E} {two}"));
    let (hint, lines) = speaking(Language::Pseudo, || {
        let volumes = [ready("C:", 1), ready("D:", 3)];
        let lines: Vec<String> = volumes.iter().map(|v| describe_volume(v).to_string()).collect();
        (state_hint(IndexState::On, &volumes, None), lines)
    });
    assert_eq!(hint.as_ref(), format!("[{} · {} ·]", lines[0], lines[1]));
}
