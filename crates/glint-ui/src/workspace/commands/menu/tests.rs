//! Tests of what the window does for the menus: the commands a person added to them, and Disk usage. What a program is
//! started with is tested where it is started (`glint_core::shell`).

use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::testing;
use glint_model::custom::CustomCommand;
use gpui_kit::{TestAppContext, VisualTestContext};

const NOTES: &str = "C:\\Work\\notes.txt";

/// A window whose person has one command, for a program that isn't on this PC.
fn open(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
    let disk = FakeDisk::new();
    disk.folder("C:\\Work", vec![file("C:\\Work", "notes.txt", 120, 0)]);
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
        state::update(cx, |settings| {
            settings.custom_commands = vec![CustomCommand {
                id: "cmd-1".into(),
                label: "Open in no such program".into(),
                program: "no-such-program-of-glint".into(),
                args: vec!["{path}".into()],
                ..CustomCommand::default()
            }];
        });
    });
    testing::open_window(cx, |window, cx| cx.new(|cx| Workspace::new(window, cx)))
}

/// Chooses the command `id` in a menu of the one file.
fn choose(id: &str, visual: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    let event = MenuEvent::CustomCommand {
        id: id.into(),
        targets: Arc::new([Target {
            path: NOTES.into(),
            is_folder: false,
        }]),
    };
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
}

#[gpui_kit::test]
fn a_command_that_cannot_run_is_told_once_core_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open(cx);
    choose("cmd-1", &mut visual, &workspace);
    assert_eq!(
        testing::notices(&mut visual),
        0,
        "core hasn't looked for the program yet"
    );
    testing::settle(&mut visual, "the failure is told", |visual| {
        testing::notices(visual) == 1
    });
}

#[gpui_kit::test]
fn a_command_taken_out_of_settings_while_its_menu_was_open_is_told_as_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open(cx);
    visual.update(|_, cx| state::update(cx, |settings| settings.custom_commands.clear()));
    choose("cmd-1", &mut visual, &workspace);
    assert_eq!(testing::notices(&mut visual), 1);
}

/// Chooses "Disk usage" in the menu of `path`: a place of the sidebar, a tile of This PC, or a folder in a list.
fn map(path: &str, visual: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    let folder = Location::from_path(path);
    let event = MenuEvent::DiskUsage { folder };
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
    visual.run_until_parked();
}

/// Where the active tab is, and whether the map is drawn there, or Time Machine.
fn shown(visual: &mut VisualTestContext) -> (String, bool, bool) {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        let (tab, path) = (
            explorer.active_tab_id(),
            explorer.current_location().text().into_owned(),
        );
        (path, disk_usage::visible(cx, tab), time_machine::visible(cx, tab))
    })
}

/// A window on `C:\\Work`, with a folder in it, one that Windows keeps closed and one that only the index lists.
fn open_on_work(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
    let disk = FakeDisk::new();
    disk.folder("C:\\Work", vec![folder("C:\\Work", "src")]);
    disk.folder("C:\\Work\\src", vec![file("C:\\Work\\src", "main.rs", 10, 0)]);
    disk.deny("C:\\closed");
    disk.index_folder("C:\\indexed", vec![file("C:\\indexed", "kept.bin", 10, 0)]);
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
    });
    let (mut visual, workspace) = testing::open_window(cx, |window, cx| cx.new(|cx| Workspace::new(window, cx)));
    visual.update(|_, cx| {
        Workspace::explorer(cx, |e, cx| {
            e.navigate(Location::from_path("C:\\Work"), explorer::NavOptions::default(), cx);
        });
    });
    visual.run_until_parked();
    (visual, workspace)
}

#[gpui_kit::test]
fn disk_usage_of_a_folder_opens_it_as_its_map_whatever_the_tab_showed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_on_work(cx);
    let tab = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    visual.update(|_, cx| time_machine::set(cx, tab, true));
    assert_eq!(shown(&mut visual), ("C:\\Work".into(), false, true));
    map("C:\\Work\\src", &mut visual, &workspace);
    assert_eq!(shown(&mut visual), ("C:\\Work\\src".into(), true, false));
    let measured = visual.update(|_, cx| disk_usage::shared(cx).read(cx).run(tab).map(|run| run.folder.clone()));
    assert_eq!(measured, Some(Location::from_path("C:\\Work\\src")));

    // The folder shown, with a search's results in its place.
    visual.update(|_, cx| {
        disk_usage::set(cx, tab, false);
        Workspace::explorer(cx, |e, cx| {
            e.run_find("main", &explorer::Wider::default(), cx).detach();
        });
    });
    visual.run_until_parked();
    let finds = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .is_some_and(|tab| tab.find.is_some())
        })
    };
    assert!(finds(&mut visual));
    map("C:\\Work\\src", &mut visual, &workspace);
    assert_eq!(shown(&mut visual), ("C:\\Work\\src".into(), true, false));
    assert!(!finds(&mut visual));
}

#[gpui_kit::test]
fn disk_usage_draws_no_map_where_nothing_could_be_listed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_on_work(cx);
    map("C:\\gone", &mut visual, &workspace);
    assert_eq!(shown(&mut visual), ("C:\\Work".into(), false, false), "the tab stays");
    map("C:\\closed", &mut visual, &workspace);
    let tab = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    assert_eq!(shown(&mut visual).0, "C:\\closed", "it says that it is closed");
    assert!(!visual.update(|_, cx| disk_usage::shows(cx, tab)));
    map("C:\\indexed", &mut visual, &workspace);
    assert_eq!(shown(&mut visual), ("C:\\indexed".into(), true, false));
}
