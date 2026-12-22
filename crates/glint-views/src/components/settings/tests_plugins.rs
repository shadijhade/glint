//! Tests of the plugins on Settings' Right-click menu page: what each row says, when they are read, and the way to
//! their folder.

use super::tests::*;
use super::*;
use crate::explorer::fake::FakeDisk;
use crate::explorer::{self, Explorer};
use crate::testing;
use glint_core::plugins::{Found, NotRead};
use glint_model::custom::Problem;
use glint_model::location::Location;
use glint_model::plugins::{Fault, Plugin};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

const FOLDER: &str = "settings-button-plugins-folder";

fn usable(id: &str, manifest: &str) -> Found {
    Found {
        id: id.into(),
        plugin: Plugin::read(id, manifest).map_err(NotRead::Fault),
    }
}

fn broken(id: &str, why: NotRead) -> Found {
    Found {
        id: id.into(),
        plugin: Err(why),
    }
}

/// Settings on the page with the plugins, over a backend that has `found`.
fn open_plugins(cx: &mut TestAppContext, found: Vec<Found>) -> (VisualTestContext, Arc<Fake>) {
    let fake = Arc::new(Fake::new());
    *lock(&fake.plugins) = found;
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "context-menu");
    (visual, fake)
}

#[gpui_kit::test]
fn a_plugins_row_has_its_commands_or_what_is_wrong_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let two = r#"{"name": "Picture tools", "commands": [
        {"label": "Halve", "run": "halve.exe {paths}"}, {"label": "Sort", "run": "sort.exe {paths}"}
    ]}"#;
    let wrong = r#"{"name": "Words", "commands": [{"label": "Count", "run": "count.exe {files}"}]}"#;
    let found = vec![usable("picture-tools", two), usable("words", wrong)];
    let (mut visual, _) = open_plugins(cx, found);
    assert_eq!(role_of(&mut visual, "Plugins"), Some(Role::Group), "a section");
    // One that can't be read goes by its folder's name.
    for (id, name, commands) in [
        ("settings-plugin-picture-tools", "Picture tools", Some("Halve, Sort")),
        ("settings-plugin-words", "words", None),
    ] {
        let row = testing::by_id(&mut visual, id);
        assert_eq!((row.label(), row.description()), (Some(name), commands));
    }
    let said = label_of(&mut visual, "settings-plugin-error-words").expect("what is wrong is said");
    assert!(said.starts_with("Command 1: ") && said.contains("{files}"), "{said}");
    assert!(!testing::has_id(&mut visual, "settings-plugin-error-picture-tools"));
}

#[test]
fn every_reason_a_folder_is_no_plugin_is_said() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let of_command = |problem| NotRead::Fault(Fault::Command { number: 2, problem });
    for (why, said) in [
        (NotRead::NoManifest, "There is no plugin.json in this folder"),
        (NotRead::TooLong, "Its plugin.json is over 256 KB"),
        (NotRead::NotUtf8, "Its plugin.json isn't saved as UTF-8"),
        (
            NotRead::Unreadable("Access is denied.".into()),
            "Couldn't read its plugin.json: Access is denied.",
        ),
        (
            NotRead::Fault(Fault::Json("trailing comma at line 3 column 1".into())),
            "Its plugin.json is wrong: trailing comma at line 3 column 1",
        ),
        (NotRead::Fault(Fault::NoCommands), "Its plugin.json has no commands"),
        (NotRead::Fault(Fault::TooManyCommands), "50 commands at most"),
        (
            of_command(Problem::HiddenCharacter('\u{202E}')),
            "Command 2: Take out the character U+202E: it can't be seen, or turns the text around",
        ),
        (
            of_command(Problem::WideGap),
            "Command 2: Take out the long row of spaces: what comes after it is easy to miss",
        ),
        (
            of_command(Problem::LongLine),
            "Command 2: A command line has 2,000 characters at most",
        ),
        (
            of_command(Problem::Unread("{plugin}/.git/a.exe".into())),
            "Command 2: Glint doesn't check “{plugin}/.git/a.exe” before each run. Use an ordinary file in the plugin's folder instead.",
        ),
        (
            of_command(Problem::NotAnExtension("tar.gz".into())),
            "Command 2: “tar.gz” isn't an extension. Write what comes after the last dot of a name, such as png.",
        ),
    ] {
        assert_eq!(plugins::words(&why).as_ref(), said);
    }
}

/// Who writes a plugin has it open in an editor beside Settings.
#[gpui_kit::test]
fn they_are_read_again_when_the_person_comes_back_to_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = open_plugins(cx, vec![broken("words", NotRead::NoManifest)]);
    assert!(testing::has_id(&mut visual, "settings-plugin-error-words"));
    let one = r#"{"name": "Words", "commands": [{"label": "Count", "run": "count.exe {paths}"}]}"#;
    *lock(&fake.plugins) = vec![usable("words", one)];
    visual.deactivate_window();
    visual.run_until_parked();
    assert!(
        testing::has_id(&mut visual, "settings-plugin-error-words"),
        "not while another window is in front"
    );
    visual.update(|window, _| window.activate_window());
    settle(&mut visual, |cx| {
        label_of(cx, "settings-plugin-words").as_deref() == Some("Words")
    });
    assert!(!testing::has_id(&mut visual, "settings-plugin-error-words"));
}

#[gpui_kit::test]
fn the_plugins_folder_opens_in_a_tab_or_says_why_it_cannot(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let explorer: Entity<Explorer> = cx.update(|cx| {
        testing::init(cx);
        let disk = FakeDisk::new();
        disk.folder(r"C:\Data\plugins", Vec::new());
        explorer::init_with(cx, disk.source());
        explorer::explorer(cx)
    });
    let (mut visual, fake) = open_plugins(cx, Vec::new());
    let tabs = |cx: &mut VisualTestContext| explorer.read_with(cx, |explorer, _| explorer.tabs().count());
    assert_eq!(tabs(&mut visual), 1);
    click(&mut visual, FOLDER);
    let said = label_of(&mut visual, "settings-plugins-error").expect("the failure is said");
    assert!(said.contains("APPDATA"), "{said}");
    assert_eq!(tabs(&mut visual), 1, "and Settings stays open");
    *lock(&fake.plugins_folder) = Some(r"C:\Data\plugins".into());
    click(&mut visual, FOLDER);
    assert!(!visual.update(WindowExt::has_active_dialog));
    assert_eq!(tabs(&mut visual), 2);
    let shown = explorer.read_with(&visual, |explorer, _| explorer.current_location().clone());
    assert_eq!(shown, Location::from_path(r"C:\Data\plugins"));
}
