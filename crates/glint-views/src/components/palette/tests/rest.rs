//! More of the palette's commands: Get access, New <kind>, the Recycle Bin's Restore and Delete for good, Calculate
//! folder sizes, New window, the panes and tabs, Invert selection, Extract all, Archive properties, and the Sending /
//! Shared rows. Each is listed exactly when it applies and yields what its menu item or button does.

use super::super::commands::{
    ArchiveTop, Change, Command, FOR_CHOOSING, Inputs, Listing, Run, Selection, Sidebar, actions, rank,
};
use crate::actions as keys;
use crate::components::menus::MenuEvent;
use crate::explorer::fake::file;
use crate::explorer::{QuarterTurn, TabId, UndoWhat, ViewMode};
use glint_model::entries::{FileEntry, FoldersAt, SortKey};
use glint_model::location::{Location, Place};
use gpui_kit::Action;
use std::path::PathBuf;

const HERE: &str = "C:\\work";

/// A change to the inputs, to make a place where something does not apply.
type Adjust = fn(&mut Inputs);

fn in_folder() -> Inputs {
    Inputs {
        path: Location::from_path(HERE),
        tab: Some(TabId(7)),
        tabs: 1,
        ..Inputs::default()
    }
}

fn find<'a>(commands: &'a [Command], id: &str) -> Option<&'a Command> {
    commands.iter().find(|c| c.id == id)
}

fn listed(inputs: &Inputs, id: &str) -> bool {
    find(&actions(inputs), id).is_some()
}

fn label(inputs: &Inputs, id: &str) -> Option<String> {
    find(&actions(inputs), id).map(|c| c.label.to_string())
}

fn run_of(inputs: &Inputs, id: &str) -> Option<Run> {
    find(&actions(inputs), id).map(|c| c.run.clone())
}

fn menu_event(inputs: &Inputs, id: &str) -> MenuEvent {
    match run_of(inputs, id) {
        Some(Run::Menu(event)) => event,
        other => panic!("{id} should be a menu item, not {other:?}"),
    }
}

fn change(inputs: &Inputs, id: &str) -> Change {
    match run_of(inputs, id) {
        Some(Run::Change(change)) => change,
        other => panic!("{id} should be a change, not {other:?}"),
    }
}

/// The inputs of a folder with these items selected.
fn choosing(entries: Vec<FileEntry>) -> Inputs {
    Inputs {
        selection: Selection {
            chosen: true,
            focused: true,
            ..Selection::default()
        },
        selected: entries.iter().map(|e| e.path.clone()).collect(),
        chosen_entries: entries,
        ..in_folder()
    }
}

/// One file of that name in the folder shown.
fn named(name: &str) -> Vec<FileEntry> {
    vec![file(HERE, name, 1, 0)]
}

/// [#210](https://github.com/shadijhade/glint/issues/210)
#[test]
fn the_sidebar_is_collapsed_or_expanded_whichever_it_is_not() {
    let mut inputs = in_folder();
    assert_eq!(label(&inputs, "sidebar").as_deref(), Some("Collapse the sidebar"));
    inputs.look.sidebar = Sidebar::Collapsed;
    assert_eq!(label(&inputs, "sidebar").as_deref(), Some("Expand the sidebar"));
}

#[test]
fn get_access_is_offered_for_a_closed_folder_windows_can_open() {
    let mut inputs = in_folder();
    assert!(!listed(&inputs, "get-access"));
    inputs.closed.shut = true;
    inputs.closed.can_get_access = true;
    assert!(matches!(change(&inputs, "get-access"), Change::GetAccess(TabId(7))));
    assert_eq!(actions(&inputs).iter().filter(|c| c.id == "get-access").count(), 1);
    // On another computer, or refused: nothing Glint can do.
    inputs.closed.can_get_access = false;
    assert!(!listed(&inputs, "get-access"));
}

#[test]
fn new_text_document_and_each_kind_are_offered_in_a_writable_folder() {
    let mut inputs = in_folder();
    inputs.new_kinds = vec![(".docx".into(), "Microsoft Word Document".into())];
    assert_eq!(menu_event(&inputs, "new-file"), MenuEvent::NewTextDocument);
    assert_eq!(
        menu_event(&inputs, "new-.docx"),
        MenuEvent::NewOfKind { ext: ".docx".into() }
    );
    assert_eq!(
        label(&inputs, "new-.docx").as_deref(),
        Some("New Microsoft Word Document")
    );
    let places: [(&str, Adjust); 4] = [
        ("a search", |i| i.listing.finding = true),
        ("a closed folder", |i| i.closed.shut = true),
        ("an archive", |i| i.listing.in_archive = true),
        ("This PC", |i| i.path = Location::default()),
    ];
    for (name, adjust) in places {
        let mut inputs = inputs.clone();
        adjust(&mut inputs);
        assert!(!listed(&inputs, "new-file"), "no new text document in {name}");
        assert!(!listed(&inputs, "new-.docx"), "no new kind in {name}");
    }
}

#[test]
fn an_archive_that_takes_files_is_offered_paste_and_the_basket_and_nothing_else_that_changes_it() {
    let mut inputs = in_folder();
    inputs.path = Location::parse("C:\\work\\pack.zip");
    inputs.listing.in_archive = true;
    inputs.files_on_clipboard = true;
    inputs.basket = 2;
    let adds = ["paste", "basket-move", "basket-copy"];
    let changes = ["paste-as-link", "new-folder", "new-file"];
    let offered = |inputs: &Inputs, ids: [&str; 3]| ids.map(|id| listed(inputs, id));
    assert_eq!(offered(&inputs, adds), [false; 3]);
    inputs.adds_files = true;
    assert_eq!(offered(&inputs, adds), [true; 3]);
    assert_eq!(offered(&inputs, changes), [false; 3]);
}

#[test]
fn the_recycle_bin_restores_and_deletes_the_selection_for_good() {
    let mut inputs = Inputs {
        path: Location::Place(Place::RecycleBin),
        tab: Some(TabId(1)),
        ..Inputs::default()
    };
    assert!(
        !listed(&inputs, "restore") && !listed(&inputs, "purge"),
        "nothing chosen"
    );
    inputs.selection.chosen = true;
    inputs.selected = vec!["C:\\$Recycle.Bin\\a".into(), "C:\\$Recycle.Bin\\b".into()];
    assert_eq!(
        menu_event(&inputs, "restore"),
        MenuEvent::Restore {
            paths: inputs.selected.clone().into()
        }
    );
    let Some(Run::Action(make)) = run_of(&inputs, "purge") else {
        panic!("Delete for good is the action Shift+Delete runs");
    };
    assert_eq!(make().name(), keys::DeletePermanently.name());
    // A folder, even with a selection, has neither.
    let folder = Inputs {
        selection: Selection {
            chosen: true,
            ..Selection::default()
        },
        ..in_folder()
    };
    assert!(!listed(&folder, "restore") && !listed(&folder, "purge"));
}

#[test]
fn beside_a_programs_dialog_there_is_only_what_helps_to_choose() {
    let mut ids: Vec<String> = Vec::new();
    for mode in [ViewMode::List, ViewMode::Grid] {
        for shut in [false, true] {
            let mut inputs = choosing(named("a.txt"));
            inputs.view.mode = mode;
            inputs.view.can_flat = true;
            inputs.closed.shut = shut;
            inputs.closed.can_get_access = shut;
            inputs.history.can_back = true;
            inputs.history.can_forward = true;
            inputs.copied_path = Some("D:\\Scans".into());
            inputs.undo = Some(UndoWhat::Delete(1));
            inputs.selection.can_reselect = Some(2);
            inputs.redo = Some(UndoWhat::Delete(1));
            inputs.tabs = 2;
            inputs.panes.dual = true;
            let elsewhere = actions(&inputs).len();
            inputs.in_dialog = true;
            let here = actions(&inputs);
            assert!(here.len() < elsewhere);
            ids.extend(here.into_iter().map(|command| command.id));
        }
    }
    // Each one that is named is a command there is.
    let missing: Vec<&&str> = FOR_CHOOSING
        .iter()
        .filter(|id| !ids.iter().any(|known| known == **id))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    for set in ["sort-", "group-", "tiles-"] {
        assert!(ids.iter().any(|id| id.starts_with(set)), "{set}");
    }
    for other in [
        "new-tab",
        "new-window",
        "dual",
        "view-columns",
        "disk-usage",
        "settings",
        "theme",
    ] {
        assert!(!ids.iter().any(|id| id == other), "{other}");
    }
}

#[test]
fn folder_sizes_need_a_listed_folder_that_is_not_a_search() {
    let mut inputs = in_folder();
    assert!(matches!(menu_event(&inputs, "sizes"), MenuEvent::FolderSizes));
    inputs.listing.finding = true;
    assert!(!listed(&inputs, "sizes"));
    inputs.listing.finding = false;
    inputs.closed.unlisted = true;
    assert!(!listed(&inputs, "sizes"));
    assert!(!listed(&Inputs::default(), "sizes"), "This PC has no folder to measure");
}

#[test]
fn new_window_opens_the_folder_shown() {
    assert_eq!(
        menu_event(&in_folder(), "new-window"),
        MenuEvent::OpenInNewWindow {
            folder: Location::from_path(HERE)
        }
    );
    assert!(listed(&Inputs::default(), "new-window"), "also from This PC");
}

#[test]
fn glints_wallpaper_is_chosen_and_one_that_is_chosen_is_shown_hidden_and_turned() {
    let mut inputs = in_folder();
    assert!(matches!(change(&inputs, "wallpaper"), Change::ChooseWallpaper));
    assert!(!listed(&inputs, "wallpaper-shown"), "no picture is chosen");
    assert!(!listed(&inputs, "wallpaper-next"));
    inputs.look.wallpaper = Some(true);
    assert!(matches!(change(&inputs, "wallpaper-shown"), Change::Wallpaper(false)));
    inputs.look.wallpaper = Some(false);
    assert!(matches!(change(&inputs, "wallpaper-shown"), Change::Wallpaper(true)));
    assert!(!listed(&inputs, "wallpaper-next"), "one picture has no next");
    inputs.look.wallpapers = true;
    assert!(matches!(change(&inputs, "wallpaper-next"), Change::NextWallpaper));
}

#[test]
fn moving_a_tab_and_evening_out_panes_need_two_panes() {
    let mut inputs = in_folder();
    inputs.tabs = 2;
    assert!(!listed(&inputs, "move-tab"), "one pane");
    inputs.panes.dual = true;
    assert!(matches!(change(&inputs, "move-tab"), Change::MoveTab(TabId(7))));
    inputs.tabs = 1;
    assert!(!listed(&inputs, "move-tab"), "a pane's only tab stays");
    inputs.panes.split = true;
    assert!(!listed(&inputs, "even-panes"), "they are even");
    inputs.panes.uneven = true;
    assert!(matches!(change(&inputs, "even-panes"), Change::EvenPanes));
    assert!(listed(&inputs, "arrange-panes") && listed(&inputs, "zoom-pane"));
    assert!(!listed(&inputs, "pin-group"), "two lists of tabs are no group");
    inputs.panes.group = Some(TabId(7));
    assert!(matches!(change(&inputs, "pin-group"), Change::PinGroup(TabId(7))));
    inputs.panes = crate::components::palette::Panes {
        uneven: true,
        ..Default::default()
    };
    for id in ["even-panes", "arrange-panes", "zoom-pane", "pin-group"] {
        assert!(!listed(&inputs, id), "{id}: one pane has nothing to lay out");
    }
}

#[test]
fn invert_selection_is_for_folders_and_searches() {
    assert!(matches!(
        change(&in_folder(), "invert-selection"),
        Change::InvertSelection
    ));
    let search = Inputs {
        path: Location::default(),
        listing: Listing {
            finding: true,
            ..Listing::default()
        },
        ..in_folder()
    };
    assert!(listed(&search, "invert-selection"));
    assert!(
        !listed(&Inputs::default(), "invert-selection"),
        "This PC lists no files"
    );
}

#[test]
fn a_group_is_selected_from_the_palette_only_where_there_are_groups() {
    let grouped = Inputs {
        selection: Selection {
            groups: true,
            ..Selection::default()
        },
        ..in_folder()
    };
    assert!(matches!(change(&grouped, "select-group"), Change::SelectGroup));
    for command in ["select-group", "fold-group", "fold-all-groups", "unfold-all-groups"] {
        assert!(listed(&grouped, command), "{command}");
        assert!(!listed(&in_folder(), command), "{command}");
    }
}

#[test]
fn extract_all_and_archive_properties_are_for_the_archive_shown() {
    let mut inputs = Inputs {
        path: Location::from_path("C:\\a\\pack.zip"),
        listing: Listing {
            in_archive: true,
            ..Listing::default()
        },
        ..in_folder()
    };
    assert!(!listed(&inputs, "extract-all") && !listed(&inputs, "archive-properties"));
    inputs.archive_outer = Some("C:\\a\\pack.zip".into());
    inputs.archive_top = Some(ArchiveTop {
        outer: "C:\\a\\pack.zip".into(),
        single_file: false,
    });
    assert_eq!(
        menu_event(&inputs, "extract-all"),
        MenuEvent::ExtractHere {
            path: "C:\\a\\pack.zip".into()
        }
    );
    assert_eq!(
        label(&inputs, "extract-all").as_deref(),
        Some("Extract all: everything into a folder next to the archive")
    );
    assert!(matches!(
        run_of(&inputs, "archive-properties"),
        Some(Run::Properties(path)) if path == std::path::Path::new("C:\\a\\pack.zip")
    ));
    // A single-file format words it differently.
    inputs.archive_top = Some(ArchiveTop {
        outer: "C:\\a\\notes.txt.gz".into(),
        single_file: true,
    });
    assert_eq!(
        label(&inputs, "extract-all").as_deref(),
        Some("Extract the file next to the archive")
    );
    // Inside the archive's folders only the properties stay.
    inputs.archive_top = None;
    assert!(!listed(&inputs, "extract-all") && listed(&inputs, "archive-properties"));
}

/// Bug: the view that the tab was in was missing under the map and Time Machine, and it is the one that leads back.
#[test]
fn every_view_leads_back_from_what_stands_in_the_files_place() {
    let mut inputs = in_folder();
    inputs.view.covered = true;
    for mode in [ViewMode::List, ViewMode::Grid, ViewMode::Photos, ViewMode::Columns] {
        inputs.view.mode = mode;
        for id in ["view-list", "view-grid", "view-photos", "view-columns", "tiles-medium"] {
            assert!(listed(&inputs, id), "{id}, from {mode:?}");
        }
        assert!(!listed(&inputs, "zoom-in"), "there are no tiles to see");
    }
}

#[test]
fn the_columns_are_chosen_where_the_list_has_its_own() {
    let mut inputs = in_folder();
    assert!(listed(&inputs, "choose-columns"));
    inputs.view.mode = ViewMode::Grid;
    assert!(!listed(&inputs, "choose-columns"), "the grid has none");
    inputs.view.mode = ViewMode::List;
    inputs.view.covered = true;
    assert!(!listed(&inputs, "choose-columns"), "the disk usage map has its place");
    inputs.view.covered = false;
    inputs.listing.finding = true;
    assert!(!listed(&inputs, "choose-columns"), "a search has its own");
    inputs.listing.finding = false;
    inputs.path = Location::parse(glint_model::paths::RECYCLE_BIN);
    assert!(!listed(&inputs, "choose-columns"), "and so has the Recycle Bin");
}

#[test]
fn the_columns_view_and_the_sorts_are_offered_where_a_list_is() {
    let mut inputs = in_folder();
    let Some(Run::Action(make)) = run_of(&inputs, "view-columns") else {
        panic!("the columns view is the ColumnsView action");
    };
    assert_eq!(make().name(), keys::ColumnsView.name());
    assert!(matches!(change(&inputs, "sort-size"), Change::Sort(SortKey::Size)));
    assert!(matches!(change(&inputs, "sort-taken"), Change::Sort(SortKey::Taken)));
    // How large they are, where there are pictures.
    assert!(!listed(&inputs, "sort-width"));
    inputs.view.media_sorts = &[SortKey::Dimensions, SortKey::Width, SortKey::Height];
    assert!(matches!(change(&inputs, "sort-width"), Change::Sort(SortKey::Width)));
    // What they take up on the disk, where Settings has it said.
    assert!(!listed(&inputs, "sort-ondisk"));
    inputs.view.size_sorts = &[SortKey::Size, SortKey::OnDisk];
    assert!(matches!(change(&inputs, "sort-ondisk"), Change::Sort(SortKey::OnDisk)));
    assert!(matches!(change(&inputs, "sort-ascending"), Change::SortOrder(false)));
    assert!(matches!(change(&inputs, "sort-descending"), Change::SortOrder(true)));
    // Typing "sort" finds the order as well as the keys.
    let typed = rank(&actions(&inputs), "sort");
    for id in ["sort-size", "sort-ascending", "sort-descending"] {
        assert!(find(&typed, id).is_some(), "{id} is found by \"sort\"");
    }
    // Where the folders are too, but not where they are now.
    inputs.view.folders_at = Some(FoldersAt::First);
    let typed = rank(&actions(&inputs), "sort f");
    assert!(find(&typed, "folders-first").is_none());
    let places = ["files-first", "folders-among"].map(|id| find(&typed, id).map(|command| command.run.clone()));
    assert!(matches!(
        places[0],
        Some(Run::Change(Change::FoldersAt(FoldersAt::Last)))
    ));
    assert!(matches!(
        places[1],
        Some(Run::Change(Change::FoldersAt(FoldersAt::Among)))
    ));
    // This PC lists nothing to sort, to group or to show another way, unless it is searched.
    inputs.path = Location::default();
    for id in [
        "view-columns",
        "sort-name",
        "sort-ascending",
        "files-first",
        "group-kind",
        "group-none",
    ] {
        inputs.listing.finding = false;
        assert!(!listed(&inputs, id), "{id} in This PC");
        inputs.listing.finding = true;
        assert!(listed(&inputs, id), "{id} in a search of This PC");
    }
}

#[test]
fn a_place_that_lists_files_has_what_every_list_has() {
    for place in [Place::RecycleBin, Place::Recent, Place::Gallery] {
        let mut inputs = Inputs {
            path: Location::Place(place),
            ..choosing(named("a.txt"))
        };
        for id in ["select-all", "invert-selection", "view-grid", "sort-name", "group-kind"] {
            assert!(listed(&inputs, id), "{id} in {place:?}");
        }
        // What is done to a file is done to it in Recent too, but not in the Recycle Bin.
        for id in ["rename", "cut", "copy", "delete", "copy-path", "properties"] {
            assert_eq!(listed(&inputs, id), place != Place::RecycleBin, "{id} in {place:?}");
        }
        inputs.selection.chosen = false;
        assert!(!listed(&inputs, "properties"), "{place:?} has none itself");
    }
}

#[test]
fn select_all_is_for_folders_and_searches_and_hop_is_anywhere() {
    let mut inputs = in_folder();
    let Some(Run::Action(make)) = run_of(&inputs, "select-all") else {
        panic!("select all is the SelectAll action");
    };
    assert_eq!(make().name(), keys::SelectAll.name());
    let search = Inputs {
        path: Location::default(),
        listing: Listing {
            finding: true,
            ..Listing::default()
        },
        ..in_folder()
    };
    assert!(listed(&search, "select-all"));
    inputs.path = Location::default();
    assert!(!listed(&inputs, "select-all"), "This PC lists no files");
    // Hop works even where nothing is listed: it is the window's.
    let Some(Run::Action(make)) = run_of(&inputs, "hop") else {
        panic!("hop is the HopMode action");
    };
    assert_eq!(make().name(), keys::HopMode.name());
}

#[test]
fn turning_pictures_mounting_checking_and_previous_versions_follow_the_selection() {
    let none = in_folder();
    for id in [
        "rotate-right",
        "rotate-left",
        "mount",
        "check-sums",
        "previous-versions",
    ] {
        assert!(!listed(&none, id), "{id} with nothing selected");
    }
    let picture = choosing(named("a.jpg"));
    let turned: std::sync::Arc<[PathBuf]> = [PathBuf::from("C:\\work\\a.jpg")].into();
    assert_eq!(
        menu_event(&picture, "rotate-right"),
        MenuEvent::Rotate {
            paths: turned.clone(),
            turn: QuarterTurn::Clockwise
        }
    );
    assert_eq!(
        menu_event(&picture, "rotate-left"),
        MenuEvent::Rotate {
            paths: turned,
            turn: QuarterTurn::Counterclockwise
        }
    );
    // A text file can't turn, but it can have previous versions where it is on a drive.
    let text = choosing(named("notes.txt"));
    assert!(!listed(&text, "rotate-right") && !listed(&text, "rotate-left"));
    assert_eq!(
        menu_event(&text, "previous-versions"),
        MenuEvent::PreviousVersions {
            path: "C:\\work\\notes.txt".into()
        }
    );
    // Mount takes exactly one disk image, Check files one checksum file.
    assert_eq!(
        menu_event(&choosing(named("disc.iso")), "mount"),
        MenuEvent::Mount {
            path: "C:\\work\\disc.iso".into()
        }
    );
    let two = choosing(vec![file(HERE, "a.iso", 1, 0), file(HERE, "b.iso", 1, 0)]);
    assert!(!listed(&two, "mount"), "one at a time");
    assert_eq!(
        menu_event(&choosing(named("sums.sha256")), "check-sums"),
        MenuEvent::CheckSums {
            path: "C:\\work\\sums.sha256".into()
        }
    );
    assert!(!listed(&choosing(named("notes.txt")), "check-sums"));
    // What is in the Recycle Bin has none of them, as its menu hasn't.
    for name in ["a.jpg", "disc.iso", "sums.sha256"] {
        let binned = Inputs {
            path: Location::Place(Place::RecycleBin),
            ..choosing(named(name))
        };
        for id in [
            "rotate-right",
            "rotate-left",
            "mount",
            "check-sums",
            "previous-versions",
        ] {
            assert!(!listed(&binned, id), "{id} of {name} in the Recycle Bin");
        }
    }
}

#[test]
fn the_baskets_jobs_are_offered_while_it_holds_something() {
    let mut inputs = in_folder();
    let jobs = [
        "basket-move",
        "basket-copy",
        "basket-zip",
        "basket-rename",
        "basket-empty",
    ];
    for id in jobs {
        assert!(!listed(&inputs, id), "{id} with an empty basket");
    }
    inputs.basket = 3;
    assert_eq!(menu_event(&inputs, "basket-move"), MenuEvent::BasketMove);
    assert_eq!(menu_event(&inputs, "basket-copy"), MenuEvent::BasketCopy);
    assert_eq!(menu_event(&inputs, "basket-zip"), MenuEvent::BasketZip);
    assert_eq!(menu_event(&inputs, "basket-rename"), MenuEvent::BasketRename);
    assert_eq!(menu_event(&inputs, "basket-empty"), MenuEvent::BasketEmpty);
    // Nothing goes into a search's results; zipping and emptying stay.
    inputs.listing.finding = true;
    assert!(!listed(&inputs, "basket-move") && !listed(&inputs, "basket-copy"));
    assert!(listed(&inputs, "basket-zip") && listed(&inputs, "basket-empty"));
}

/// In the basket's drawer "Zip" is clear. In the palette the basket's jobs stand among those of the selection, so each
/// says that it is the basket's, and what is typed finds the selection's first.
#[test]
fn the_baskets_jobs_name_the_basket_and_come_after_the_selections() {
    let jobs = [
        "basket-move",
        "basket-copy",
        "basket-zip",
        "basket-rename",
        "basket-empty",
    ];
    let inputs = Inputs {
        basket: 3,
        ..choosing(vec![file(HERE, "a.txt", 1, 0), file(HERE, "b.txt", 1, 0)])
    };
    for id in jobs {
        let name = label(&inputs, id).unwrap_or_default();
        assert!(name.to_lowercase().contains("basket"), "{id} is called {name:?}");
    }
    let all = actions(&inputs);
    let place = |typed: &str, id: &str| {
        let found = rank(&all, typed);
        found.iter().position(|c| c.id == id).unwrap_or_else(|| {
            let found: Vec<&str> = found.iter().map(|c| c.label.as_ref()).collect();
            panic!("{typed:?} doesn't find {id}: {found:?}")
        })
    };
    assert!(place("zip", "compress") < place("zip", "basket-zip"));
    assert!(place("rename", "batch-rename") < place("rename", "basket-rename"));
    for id in jobs {
        assert!(
            place("basket", id) > place("basket", "basket-drawer"),
            "{id} comes before the drawer"
        );
    }
}
