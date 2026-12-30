//! The commands that do things to files, the tools, and the saved searches: each is listed exactly when it
//! applies, and choosing it gives the run its menu item would.

use super::super::commands::{Command, Inputs, Listing, Run, Selection, actions, actions_with, all, rank};
use crate::actions as keys;
use crate::components::menus::{CompressFormat, MenuEvent};
use crate::explorer::JobKind;
use crate::explorer::fake::{file, folder};
use crate::kit::prelude::IconName;
use glint_core::openers::Opener;
use glint_model::custom::{CustomCommand, Kinds, Scope};
use glint_model::entries::attr;
use glint_model::location::{Location, Place};
use glint_model::paths::into_text;
use glint_model::plugins::Plugin;
use glint_model::store::SavedSearch;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const HERE: &str = "C:\\work";

/// Inputs for a writable folder with `names` selected (files, or folders when they end in `/`).
fn with_selected(names: &[&str]) -> Inputs {
    let entries: Vec<_> = names
        .iter()
        .map(|name| match name.strip_suffix('/') {
            Some(dir) => folder(HERE, dir),
            None => file(HERE, name, 10, 0),
        })
        .collect();
    Inputs {
        path: Location::from_path(HERE),
        tabs: 1,
        selection: Selection {
            chosen: !entries.is_empty(),
            ..Selection::default()
        },
        selected: entries.iter().map(|e| e.path.clone()).collect(),
        chosen_entries: entries,
        ..Inputs::default()
    }
}

fn find<'a>(commands: &'a [Command], id: &str) -> Option<&'a Command> {
    commands.iter().find(|c| c.id == id)
}

fn menu_event(command: &Command) -> MenuEvent {
    match &command.run {
        Run::Menu(event) => event.clone(),
        other => panic!("{} should be a menu item, not {other:?}", command.id),
    }
}

fn path(name: &str) -> String {
    format!("{HERE}\\{name}")
}

#[test]
fn saved_searches_are_places_that_run_the_search_in_their_folder() {
    let mut inputs = with_selected(&[]);
    inputs.saved_searches = vec![
        SavedSearch {
            query: "invoice".into(),
            folder: Location::parse("D:\\Docs"),
        },
        SavedSearch {
            query: "holiday".into(),
            folder: Location::default(),
        },
    ];
    let commands = all(&inputs);
    let one = find(&commands, "search:D:\\Docs\ninvoice").expect("a saved search is listed");
    assert_eq!(one.label.as_ref(), "invoice");
    assert_eq!(one.detail.as_deref(), Some("Saved search in D:\\Docs"));
    assert!(matches!(&one.run, Run::Saved(s) if s.query == "invoice" && s.folder == Location::parse("D:\\Docs")));
    let everywhere = find(&commands, "search:every drive\nholiday").expect("one for every drive");
    assert_eq!(everywhere.detail.as_deref(), Some("Saved search in every drive"));
    assert!(matches!(&everywhere.run, Run::Saved(s) if s.folder.is_this_pc()));
}

#[test]
fn emptying_the_recycle_bin_is_always_offered_and_asks_the_window_to_confirm() {
    for path in [HERE, "", "recycle-bin:"] {
        let inputs = Inputs {
            path: Location::parse(path),
            ..Inputs::default()
        };
        let commands = actions(&inputs);
        let empty = find(&commands, "empty-bin").expect("listed everywhere");
        assert_eq!(menu_event(empty), MenuEvent::EmptyRecycleBin);
    }
}

#[test]
fn a_video_is_offered_compress() {
    let commands = actions(&with_selected(&["clip.mp4"]));
    let p = path("clip.mp4");
    assert_eq!(
        menu_event(find(&commands, "compress").unwrap()),
        MenuEvent::Compress {
            paths: [p].into(),
            format: CompressFormat::Zip
        }
    );
}

#[test]
fn nothing_selected_offers_none_of_the_selection_commands() {
    let commands = actions(&with_selected(&[]));
    for id in ["compress", "copy-other"] {
        assert!(find(&commands, id).is_none(), "{id}");
    }
}

#[test]
fn the_commands_of_the_item_menu_are_there_for_the_selection() {
    let listed = |inputs: &Inputs| -> Vec<&str> {
        let commands = actions(inputs);
        let ids = ["rename", "cut", "copy", "delete", "paste"];
        ids.into_iter().filter(|id| find(&commands, id).is_some()).collect()
    };
    assert_eq!(listed(&with_selected(&[])), ["paste"]);
    let mut one = with_selected(&["a.txt"]);
    assert_eq!(listed(&one), ["rename", "cut", "copy", "delete", "paste"]);
    assert_eq!(
        listed(&with_selected(&["a.txt", "b.txt"])),
        ["cut", "copy", "delete", "paste"],
        "several are renamed by the batch rename"
    );
    one.listing.in_archive = true;
    assert_eq!(listed(&one), ["copy"], "nothing in an archive changes");
}

#[test]
fn copy_path_says_whose_path_it_copies() {
    let label = |inputs: &Inputs| find(&actions(inputs), "copy-path").map(|row| row.label.to_string());
    let of = |names: &[&str]| label(&with_selected(names)).expect("the row");
    assert_eq!(of(&[]), "Copy this folder's path");
    assert_eq!(of(&["a.txt"]), "Copy path");
    assert_eq!(of(&["a.txt", "b.txt"]), "Copy paths");
    // A search is no folder, but what it finds has a path.
    let search = |names: &[&str]| {
        let mut inputs = with_selected(names);
        inputs.listing.finding = true;
        label(&inputs)
    };
    assert_eq!(search(&[]), None);
    assert_eq!(search(&["a.txt"]).as_deref(), Some("Copy path"));
}

/// What a server shares is opened, copied and looked at. Only the server itself adds a share, renames one or takes one
/// away, so what would isn't offered.
#[test]
fn a_servers_shares_are_offered_only_what_can_be_done_with_them() {
    let selected = |folder_shown: &str, name: &str| {
        let item = folder(folder_shown, name);
        Inputs {
            path: Location::from_path(folder_shown),
            other_pane: Some(Location::from_path(HERE)),
            selection: Selection {
                chosen: true,
                ..Selection::default()
            },
            selected: vec![item.path.clone()],
            chosen_entries: vec![item],
            ..with_selected(&[])
        }
    };
    let offered = |inputs: &Inputs, ids: &[&str]| -> Vec<bool> {
        let commands = actions_with(inputs, &["Red".to_owned()]);
        ids.iter().map(|id| find(&commands, id).is_some()).collect()
    };
    let for_a_folder = [
        "new-folder",
        "new-file",
        "batch-rename",
        "paste-queued",
        "sizes",
        "disk-usage",
        "time-machine",
        "terminal",
        "timeline",
        "export-marks",
    ];
    let for_what_is_in_one = [
        "compress",
        "move-other",
        "label-0",
        "edit-tags",
        "edit-comment",
        "clear-marks",
        "put-in-new-folder",
    ];
    let for_shares_too = [
        "explorer",
        "pin",
        "copy-path",
        "copy-other",
        "add-to-basket",
        "properties",
    ];
    let share = selected(r"\\nas", "photos");
    assert_eq!(offered(&share, &for_a_folder), [false; 10]);
    assert_eq!(offered(&share, &for_what_is_in_one), [false; 7]);
    assert_eq!(offered(&share, &for_shares_too), [true; 6]);
    // In a share everything is as on a disk.
    let in_it = selected(r"\\nas\photos", "2026");
    assert_eq!(offered(&in_it, &for_a_folder), [true; 10]);
    assert_eq!(offered(&in_it, &for_what_is_in_one), [true; 7]);
    assert_eq!(offered(&in_it, &for_shares_too), [true; 6]);
    // With nothing selected Properties would be the server's, and Windows has none for it.
    let server = Inputs {
        path: Location::from_path(r"\\nas"),
        ..with_selected(&[])
    };
    assert_eq!(offered(&server, &["properties"]), [false]);
}

/// Windows' shell alone reaches what is on a phone: it copies, renames and deletes there, and no tool finds it by its path.
#[test]
fn on_a_phone_files_and_folders_are_handled_and_no_tool_is_offered() {
    let storage = r"shell:Devices\Pixel 8\Storage";
    let mut photo = file(storage, "a.jpg", 10, 0);
    photo.attrs |= attr::ON_DEVICE;
    let on_phone = Inputs {
        path: Location::parse(storage),
        other_pane: Some(Location::from_path(HERE)),
        files_on_clipboard: true,
        selected: vec![photo.path.clone()],
        chosen_entries: vec![photo.clone()],
        ..with_selected(&["a.jpg"])
    };
    let commands = actions_with(&on_phone, &["Red".to_owned()]);
    let offered = |id: &str| find(&commands, id).is_some();
    let handled = [
        "new-folder",
        "copy-other",
        "move-other",
        "copy-path",
        "add-to-basket",
        "properties",
        "explorer",
    ];
    for id in handled {
        assert!(offered(id), "{id}");
    }
    let tools = [
        "new-file",
        "batch-rename",
        "paste-queued",
        "paste-as-link",
        "sizes",
        "disk-usage",
        "time-machine",
        "terminal",
        "timeline",
        "export-marks",
        "cleanup",
        "compress",
        "label-0",
        "edit-tags",
        "put-in-new-folder",
        "check-sums",
        "xray",
    ];
    for id in tools {
        assert!(!offered(id), "{id}");
    }
    // The phone's list of its storages is its own.
    let phone = Inputs {
        path: Location::parse(r"shell:Devices\Pixel 8"),
        ..with_selected(&[])
    };
    assert!(find(&actions(&phone), "new-folder").is_none());
}

#[test]
fn what_was_copied_goes_into_each_of_several_folders() {
    let offered = |inputs: &Inputs| find(&actions(inputs), "paste-into-each").map(menu_event);
    assert_eq!(offered(&with_selected(&["docs/"])), None);
    assert_eq!(offered(&with_selected(&["docs/", "a.txt"])), None);
    let mut two = with_selected(&["docs/", "src/"]);
    let folders = ["docs", "src"].map(|name| folder(HERE, name).path).to_vec();
    assert_eq!(offered(&two), Some(MenuEvent::PasteIntoEach { folders }));
    two.listing.in_archive = true;
    assert_eq!(offered(&two), None);
}

/// Both are offered where a new folder is.
#[test]
fn the_selection_goes_into_a_new_folder_and_everything_comes_out_of_one() {
    let offered = |inputs: &Inputs| {
        let commands = actions(inputs);
        ["new-folder", "put-in-new-folder", "take-out"].map(|id| find(&commands, id).is_some())
    };
    assert_eq!(offered(&with_selected(&[])), [true, false, false]);
    assert_eq!(offered(&with_selected(&["a.txt", "docs/"])), [true, true, false]);
    let mut one = with_selected(&["docs/"]);
    one.comes_apart = Some(folder(HERE, "docs"));
    assert_eq!(offered(&one), [true; 3]);
    let commands = actions(&one);
    let gather = find(&commands, "put-in-new-folder").unwrap();
    assert_eq!(gather.shortcut.as_deref(), Some("F7"));
    let take_out = find(&commands, "take-out").unwrap();
    assert_eq!(take_out.label.as_ref(), "Take everything out of “docs”");
    let docs = folder(HERE, "docs");
    assert_eq!(menu_event(take_out), MenuEvent::TakeOut { folder: docs });
    let places: [fn(&mut Inputs); 3] = [
        |inputs| inputs.listing.in_archive = true,
        |inputs| inputs.listing.finding = true,
        |inputs| inputs.closed.shut = true,
    ];
    for change in places {
        let mut there = one.clone();
        change(&mut there);
        assert_eq!(offered(&there), [false; 3]);
    }
}

#[test]
fn an_archive_extracts_by_name_and_inside_one_nothing_is_compressed() {
    let mut inputs = with_selected(&["bundle.zip"]);
    let commands = actions(&inputs);
    let extract = find(&commands, "extract").expect("one archive selected");
    assert_eq!(extract.label.as_ref(), "Extract “bundle.zip” here");
    assert_eq!(
        menu_event(extract),
        MenuEvent::ExtractHere {
            path: path("bundle.zip").into()
        }
    );
    inputs.listing.in_archive = true;
    inputs.archive_outer = Some("C:\\work\\bundle.zip".into());
    let inside = actions(&inputs);
    assert!(find(&inside, "extract").is_none() && find(&inside, "compress").is_none());
    assert_eq!(
        menu_event(find(&inside, "explorer-archive").unwrap()),
        MenuEvent::RevealArchive {
            archive: "C:\\work\\bundle.zip".into()
        }
    );
    assert!(
        find(&inside, "explorer").is_none(),
        "an archive is not a folder on disk"
    );
}

#[test]
fn the_other_pane_gets_copies_and_moves_of_the_selection() {
    let mut inputs = with_selected(&["a.txt", "b.txt"]);
    assert!(find(&actions(&inputs), "copy-other").is_none(), "one pane only");
    inputs.panes.dual = true;
    inputs.other_pane = Some(Location::from_path("D:\\Elsewhere"));
    let commands = actions(&inputs);
    let both: Arc<[PathBuf]> = [path("a.txt").into(), path("b.txt").into()].into();
    assert_eq!(
        menu_event(find(&commands, "copy-other").unwrap()),
        MenuEvent::CopyToOtherPane {
            paths: both.clone(),
            kind: JobKind::Copy
        }
    );
    assert_eq!(
        menu_event(find(&commands, "move-other").unwrap()),
        MenuEvent::CopyToOtherPane {
            paths: both,
            kind: JobKind::Move
        }
    );
    assert!(matches!(&find(&commands, "open-here").unwrap().run, Run::Navigate(p) if p.text() == "D:\\Elsewhere"));
    let show = find(&commands, "open-other").unwrap();
    assert!(matches!(&show.run, Run::Action(make) if make().name() == gpui_kit::Action::name(&keys::ShowInOtherPane)));
    assert_eq!(show.shortcut.as_deref(), Some("Ctrl+Shift+O"));
    // Nothing is moved out of an archive or a closed folder.
    inputs.listing.in_archive = true;
    let commands = actions(&inputs);
    assert!(find(&commands, "copy-other").is_some() && find(&commands, "move-other").is_none());
    inputs.listing.in_archive = false;
    inputs.closed.shut = true;
    assert!(find(&actions(&inputs), "move-other").is_none());
    inputs.closed.shut = false;
    inputs.selection.chosen = false;
    assert!(find(&actions(&inputs), "copy-other").is_none(), "nothing chosen");
}

fn tools_inputs() -> Inputs {
    let mut inputs = with_selected(&["notes.txt"]);
    inputs.openers = vec![
        Opener {
            id: "vscode",
            name: "VS Code",
            terminal: false,
            path: "code.exe".into(),
        },
        Opener {
            id: "wt",
            name: "Windows Terminal",
            terminal: true,
            path: "wt.exe".into(),
        },
    ];
    inputs
}

#[test]
fn the_tools_of_a_folder_you_can_change_are_offered() {
    let commands = actions(&tools_inputs());
    let here = Location::parse(HERE);
    assert!(matches!(&find(&commands, "terminal").unwrap().run, Run::Terminal(p) if *p == here));
    assert!(matches!(&find(&commands, "explorer").unwrap().run, Run::FileExplorer(p) if *p == here));
    let editor = find(&commands, "open-in-vscode").unwrap();
    assert_eq!(editor.label.as_ref(), "Open this folder in VS Code");
    assert!(matches!(
        &editor.run,
        Run::OpenIn { opener, name, path } if opener == "vscode" && name == "VS Code" && *path == Path::new(HERE)
    ));
    assert!(find(&commands, "open-in-wt").is_some());
}

#[test]
fn a_closed_folder_a_search_and_an_archive_take_the_tools_away() {
    let mut shut = tools_inputs();
    shut.closed.shut = true;
    let commands = actions(&shut);
    for id in ["terminal", "open-in-vscode", "timeline", "cleanup"] {
        assert!(find(&commands, id).is_none(), "{id} in a closed folder");
    }
    assert!(find(&commands, "history").is_some());
    let mut finding = tools_inputs();
    finding.listing.finding = true;
    let commands = actions(&finding);
    assert!(find(&commands, "paste-queued").is_none());
    let mut archive = tools_inputs();
    archive.listing.in_archive = true;
    let commands = actions(&archive);
    for id in ["terminal", "open-in-vscode", "explorer", "timeline", "cleanup"] {
        assert!(find(&commands, id).is_none(), "{id} in an archive");
    }
}

/// A command the person added, called `label`.
fn custom(label: &str, scope: Scope, kinds: Kinds) -> CustomCommand {
    CustomCommand {
        id: label.to_lowercase(),
        label: label.into(),
        program: "tool.exe".into(),
        scope,
        kinds,
        ..CustomCommand::default()
    }
}

/// The person's commands that `inputs` offer, each with the paths it runs on.
fn customs(inputs: &Inputs) -> Vec<(String, Vec<PathBuf>)> {
    actions(inputs)
        .iter()
        .filter(|command| command.id.starts_with("custom-"))
        .map(|command| match menu_event(command) {
            MenuEvent::CustomCommand { id, targets } => {
                assert_eq!(command.id, format!("custom-{id}"));
                let paths = targets.iter().map(|target| target.path.clone()).collect();
                (command.label.to_string(), paths)
            }
            other => panic!("{} runs {other:?}", command.id),
        })
        .collect()
}

#[test]
fn the_persons_commands_run_on_the_selection_their_menu_has_them_for_and_else_on_the_folder() {
    let commands = vec![
        custom("Both", Scope::Both, Kinds::Any),
        custom("Files or here", Scope::Both, Kinds::Files),
        custom("Files", Scope::Items, Kinds::Files),
        custom("Here", Scope::Folders, Kinds::Any),
        CustomCommand {
            enabled: false,
            ..custom("Off", Scope::Both, Kinds::Any)
        },
    ];
    let with = |names: &[&str]| Inputs {
        custom: commands.clone(),
        ..with_selected(names)
    };
    let row = |label: &str, paths: &[&str]| (label.to_string(), paths.iter().map(PathBuf::from).collect::<Vec<_>>());
    let (file, docs) = (path("a.txt"), path("docs"));
    assert_eq!(
        customs(&with(&["a.txt"])),
        [
            row("Both", &[&file]),
            row("Files or here", &[&file]),
            row("Files", &[&file]),
            row("Here", &[HERE]),
        ]
    );
    assert_eq!(
        customs(&with(&["a.txt", "docs/"])),
        [
            row("Both", &[&file, &docs]),
            row("Files or here", &[HERE]),
            row("Here", &[HERE]),
        ]
    );
    let here = [
        row("Both", &[HERE]),
        row("Files or here", &[HERE]),
        row("Here", &[HERE]),
    ];
    assert_eq!(customs(&with(&[])), here);
    // Nothing in an archive or a closed folder can be handed to another program.
    let mut archive = with(&["a.txt"]);
    archive.listing.in_archive = true;
    archive.chosen_entries[0].attrs |= attr::IN_ARCHIVE;
    assert_eq!(customs(&archive), []);
    let mut shut = with(&["a.txt"]);
    shut.closed.shut = true;
    shut.chosen_entries[0].attrs |= attr::CLOSED;
    assert_eq!(customs(&shut), []);
    // A place holds items, and is no folder.
    let recent = Inputs {
        path: Location::Place(Place::Recent),
        ..with(&["a.txt"])
    };
    assert_eq!(
        customs(&recent),
        [
            row("Both", &[&file]),
            row("Files or here", &[&file]),
            row("Files", &[&file]),
        ]
    );
}

#[test]
fn a_persons_command_is_found_by_its_label_and_has_its_icon() {
    let mut inputs = with_selected(&[]);
    inputs.custom = vec![CustomCommand {
        icon: Some("wrench".into()),
        ..custom("Öffne im WSL", Scope::Both, Kinds::Any)
    }];
    let offered = all(&inputs);
    let found = rank(&offered, "wsl");
    assert_eq!(found[0].label.as_ref(), "Öffne im WSL");
    assert_eq!(found[0].icon, IconName::Wrench);
}

/// The commands of plugins that `inputs` offer, each with the paths it runs on.
fn of_plugins(inputs: &Inputs) -> Vec<(String, Vec<PathBuf>)> {
    let commands = actions(inputs);
    let offered = commands.iter().filter(|command| command.id.starts_with("plugin:"));
    let asked = offered.map(|command| match menu_event(command) {
        MenuEvent::PluginCommand {
            plugin,
            label,
            title,
            targets,
        } => {
            assert_eq!(command.id, format!("plugin:{plugin}:{label}"));
            assert_eq!(command.label, title);
            (label, targets.iter().map(|target| target.path.clone()).collect())
        }
        other => panic!("{} runs {other:?}", command.id),
    });
    asked.collect()
}

#[test]
fn a_plugins_commands_are_for_the_selection_or_the_folder_and_found_by_the_plugins_name_too() {
    let manifest = r#"{"name": "Picture tools", "commands": [
        {"label": "Halve", "run": "halve.exe {paths}", "types": ["png"], "icon": "wrench"},
        {"label": "Sort", "run": "sort.exe {paths}"}
    ]}"#;
    let plugin = Plugin::read("picture-tools", manifest).expect("a manifest without a fault");
    let with = |names: &[&str]| Inputs {
        plugins: Arc::new([plugin.clone()]),
        ..with_selected(names)
    };
    let row = |label: &str, paths: &[&str]| (label.to_string(), paths.iter().map(PathBuf::from).collect::<Vec<_>>());
    let (picture, words) = (path("a.png"), path("a.txt"));
    assert_eq!(
        of_plugins(&with(&["a.png"])),
        [row("Halve", &[&picture]), row("Sort", &[&picture])]
    );
    assert_eq!(
        of_plugins(&with(&["a.png", "a.txt"])),
        [row("Sort", &[&picture, &words])]
    );
    assert_eq!(of_plugins(&with(&[])), [row("Sort", &[HERE])]);
    let mut archive = with(&["a.png"]);
    archive.listing.in_archive = true;
    archive.chosen_entries[0].attrs |= attr::IN_ARCHIVE;
    assert_eq!(of_plugins(&archive), []);

    let offered = all(&with(&["a.png"]));
    let found = rank(&offered, "picture tools");
    let found: Vec<_> = found.iter().map(|command| command.label.as_ref()).collect();
    assert!(found.contains(&"Halve") && found.contains(&"Sort"), "{found:?}");
    let halve = find(&offered, "plugin:picture-tools:Halve").expect("it is offered");
    assert_eq!(
        (halve.icon, halve.detail.as_deref()),
        (IconName::Wrench, Some("Picture tools"))
    );
}

#[test]
fn paste_as_link_is_listed_only_while_files_are_on_the_clipboard() {
    assert!(find(&actions(&with_selected(&[])), "paste-as-link").is_none());
    let inputs = Inputs {
        files_on_clipboard: true,
        ..with_selected(&[])
    };
    let commands = actions(&inputs);
    let command = find(&commands, "paste-as-link").expect("listed with files on the clipboard");
    assert_eq!(menu_event(command), MenuEvent::PasteAsLink { folder: HERE.into() });
    // Not into a search's results.
    let finding = Inputs {
        listing: Listing {
            finding: true,
            ..Listing::default()
        },
        ..inputs
    };
    assert!(find(&actions(&finding), "paste-as-link").is_none());
}

#[test]
fn clean_up_is_listed_for_a_folder_on_a_disk_only() {
    let cleanup = |inputs: &Inputs| find(&actions(inputs), "cleanup").is_some();
    assert!(cleanup(&with_selected(&[])), "a folder on a disk is cleaned");
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let cases: [(&str, Inputs); 5] = [
        (
            "an archive",
            Inputs {
                listing: Listing {
                    in_archive: true,
                    ..Listing::default()
                },
                ..with_selected(&[])
            },
        ),
        (
            "a closed folder",
            Inputs {
                closed: super::super::commands::Closed {
                    shut: true,
                    ..super::super::commands::Closed::default()
                },
                ..with_selected(&[])
            },
        ),
        (
            "This PC",
            Inputs {
                path: Location::default(),
                ..with_selected(&[])
            },
        ),
        (
            "the Recycle Bin",
            Inputs {
                path: Location::parse(glint_model::paths::RECYCLE_BIN),
                ..with_selected(&[])
            },
        ),
        (
            "Windows' own folder",
            Inputs {
                path: Location::from_path(format!("{windows}\\System32")),
                ..with_selected(&[])
            },
        ),
    ];
    for (what, inputs) in cases {
        assert!(!cleanup(&inputs), "{what} is not cleaned");
    }
}

#[test]
fn the_folders_own_tools_ask_about_the_folder() {
    let commands = actions(&with_selected(&[]));
    let folder_event = |id: &str| menu_event(find(&commands, id).unwrap_or_else(|| panic!("{id} is listed")));
    assert_eq!(folder_event("timeline"), MenuEvent::Timeline { folder: HERE.into() });
    assert_eq!(folder_event("cleanup"), MenuEvent::Cleanup { folder: HERE.into() });
    assert_eq!(
        folder_event("paste-queued"),
        MenuEvent::PasteQueued { folder: HERE.into() }
    );
}

#[test]
fn one_selected_item_is_what_x_ray_names() {
    let mut inputs = with_selected(&["a.txt"]);
    inputs.focus_path = Some(path("a.txt"));
    let commands = actions(&inputs);
    assert_eq!(
        menu_event(find(&commands, "file-xray").unwrap()),
        MenuEvent::XRay { path: path("a.txt") }
    );
    // Nothing on the keyboard or selected: nothing to X-Ray.
    assert!(find(&actions(&with_selected(&[])), "file-xray").is_none());
}

#[test]
fn history_comparing_undo_and_redo_use_actions_when_they_have_them() {
    let none = actions(&with_selected(&[]));
    for id in ["compare-files", "undo", "redo"] {
        assert!(find(&none, id).is_none(), "{id}");
    }
    let history = find(&none, "history").unwrap();
    let shows_history = keys::ShowHistory { query: String::new() };
    assert!(matches!(&history.run, Run::Action(make) if make().name() == gpui_kit::Action::name(&shows_history)));
    let mut inputs = with_selected(&["a.txt", "b.txt"]);
    inputs.pair = Some(((path("a.txt"), "a.txt".into()), (path("b.txt"), "b.txt".into())));
    inputs.undo = Some(crate::explorer::UndoWhat::Copy(2));
    inputs.redo = Some(crate::explorer::UndoWhat::Move(3));
    let commands = actions(&inputs);
    let compare = find(&commands, "compare-files").unwrap();
    assert_eq!(compare.label.as_ref(), "Compare “a.txt” and “b.txt”");
    assert!(matches!(&compare.run, Run::Action(make) if make().name() == gpui_kit::Action::name(&keys::CompareFiles)));
    let undo = find(&commands, "undo").unwrap();
    assert_eq!(undo.label.as_ref(), "Undo the copy of 2 items");
    assert!(matches!(&undo.run, Run::Action(make) if make().name() == gpui_kit::Action::name(&keys::Undo)));
    let redo = find(&commands, "redo").unwrap();
    assert_eq!(
        (redo.label.as_ref(), redo.detail.as_deref()),
        ("Redo", Some("Moved 3 items"))
    );
    assert!(matches!(&redo.run, Run::Action(make) if make().name() == gpui_kit::Action::name(&keys::Redo)));
}

/// The batch rename's row says what `Explorer::batch_rename` opens with: one selected item is renamed with F2, so
/// the row is the folder's then too.
#[test]
fn batch_rename_names_the_selection_only_when_it_is_several_items() {
    let label = |names: &[&str]| {
        find(&actions(&with_selected(names)), "batch-rename")
            .unwrap()
            .label
            .clone()
    };
    assert_eq!(label(&[]).as_ref(), "Rename items in this folder");
    assert_eq!(label(&["a.txt"]).as_ref(), "Rename items in this folder");
    assert_eq!(label(&["a.txt", "b.txt"]).as_ref(), "Rename the selected items");
    // In a search and the flat view there is no folder to rename the items of, but what is selected can be.
    let in_search = |names: &[&str]| {
        let mut inputs = with_selected(names);
        inputs.listing.finding = true;
        find(&actions(&inputs), "batch-rename").is_some()
    };
    assert!(!in_search(&["a.txt"]) && in_search(&["a.txt", "b.txt"]));
}

#[test]
fn connections_are_always_there_and_share_follows_the_selection() {
    let commands = actions(&Inputs::default());
    assert!(matches!(&find(&commands, "add-remote").unwrap().run, Run::AddRemote));
    assert!(find(&commands, "share").is_none(), "nothing chosen, nothing to share");
    let commands = actions(&with_selected(&["a.txt"]));
    let share = find(&commands, "share").unwrap();
    assert_eq!(share.label.as_ref(), "Share the selection…");
    assert_eq!(
        menu_event(share),
        MenuEvent::Share {
            paths: [path("a.txt")].into()
        }
    );
}

#[test]
fn converting_to_utf8_is_offered_for_a_selection_of_text_files_only() {
    // Text files: one or many, each its own file.
    let one = actions(&with_selected(&["old.txt"]));
    let convert = find(&one, "to-utf8").expect("a text file is offered it");
    assert_eq!(
        convert.label.as_ref(),
        "Convert the selected text files to UTF-8 (old Arabic, Cyrillic and other encodings)"
    );
    match &convert.run {
        Run::ToUtf8(paths) => assert_eq!(paths, &vec![path("old.txt")]),
        other => panic!("it should convert the selection, not {other:?}"),
    }
    let many = actions(&with_selected(&["a.txt", "b.csv", "c.md"]));
    match &find(&many, "to-utf8").expect("text files").run {
        Run::ToUtf8(paths) => assert_eq!(paths, &["a.txt", "b.csv", "c.md"].map(path).to_vec()),
        other => panic!("{other:?}"),
    }
    // Nothing selected, a folder, a picture, or one of several that is not text: not offered.
    for names in [&[][..], &["sub/"], &["a.png"], &["a.txt", "b.png"], &["a.txt", "sub/"]] {
        let commands = actions(&with_selected(names));
        assert!(find(&commands, "to-utf8").is_none(), "{names:?}");
    }
    // A file in an archive, the Recycle Bin or a closed folder is not rewritten where it is.
    for (folder, name, mark) in [
        (r"C:\work\bundle.zip", "a.txt", attr::IN_ARCHIVE),
        (r"C:\$Recycle.Bin\S-1-5-21-1-2-3-1001", "$R8K2J1Q.txt", attr::RECYCLED),
        (r"C:\Users\Other", "a.txt", attr::CLOSED),
    ] {
        let mut chosen = with_selected(&[]);
        let mut entry = file(folder, name, 10, 0);
        entry.attrs |= mark;
        chosen.selected = vec![entry.path.clone()];
        chosen.chosen_entries = vec![entry];
        chosen.selection.chosen = true;
        assert!(find(&actions(&chosen), "to-utf8").is_none(), "{folder}");
    }
}

#[test]
fn add_to_basket_is_listed_for_a_selection_and_carries_its_paths() {
    assert!(find(&actions(&with_selected(&[])), "add-to-basket").is_none());
    let inputs = with_selected(&["a.txt", "b.txt"]);
    let commands = actions(&inputs);
    let command = find(&commands, "add-to-basket").expect("listed while something is selected");
    assert_eq!(command.shortcut.as_deref(), Some("Ctrl+Shift+B"));
    assert_eq!(
        menu_event(command),
        MenuEvent::BasketAdd {
            paths: inputs.selected.iter().map(into_text).collect()
        }
    );
    let archive = Inputs {
        listing: Listing {
            in_archive: true,
            ..Listing::default()
        },
        ..inputs
    };
    assert!(find(&actions(&archive), "add-to-basket").is_none());
}
