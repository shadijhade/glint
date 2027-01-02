//! Tests of what the right-click menus hold and in which order (0.16: the most important first, a short section
//! for each kind of file, the rest under More, nothing that can't apply).

use super::tests::{an_archive, ctx, english, find, in_order, labels, submenu, text, with_attrs};
use super::tests_keys::{keys, top_rows};
use super::*;
use crate::explorer::QuarterTurn;
use crate::explorer::fake::{file_at, folder, path_with_unit};
use glint_model::aware::{Inside, Probed};
use glint_model::entries::{FoldersAt, SortKey, attr};
use glint_model::location::Place;

/// The rows a menu has at its top level (not the strip's buttons, headings or lines).
fn top(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .filter_map(|node| match node {
            Node::Item(e) => Some(e.label.to_string()),
            Node::Menu { label, .. } => Some(format!("{label}>")),
            _ => None,
        })
        .collect()
}

#[test]
fn a_single_items_top_level_has_at_most_twelve_rows() {
    let _guard = english();
    let kinds = [
        text("a.jpg"),
        text("a.mp4"),
        text("a.mp3"),
        text("a.pdf"),
        text("setup.exe"),
        text("a.txt"),
        text("a.docx"),
        text("a.csv"),
        text("pack.zip"),
        text("os.iso"),
        folder("C:\\x", "docs"),
    ];
    for entry in kinds {
        let c = ItemCtx {
            comes_apart: Some(entry.clone()).filter(|entry| entry.dir),
            ..ctx()
        };
        let menu = item_menu(std::slice::from_ref(&entry), &c);
        let rows = top(&menu);
        assert_eq!(top_rows(&menu), rows.len());
        assert!(rows.len() <= 12, "{}: {} rows {rows:?}", entry.name, rows.len());
    }
}

#[test]
fn a_picture_leads_with_open_then_its_own_section_then_organize_then_more() {
    let _guard = english();
    let menu = item_menu(&[text("a.jpg")], &ctx());
    assert_eq!(
        labels(&menu),
        [
            "[Cut|Copy|Rename|Copy path|Share…|Pin to sidebar|Delete]",
            "Open",
            "Open with…",
            "Quick Look",
            "# Picture",
            "Rotate right",
            "Rotate left",
            "Set as desktop background",
            "Copy the text in it",
            "-",
            "Move or copy to>",
            "Compress to>",
            "More>",
            "-",
            "Properties",
            "Show more options",
        ]
    );
}

#[test]
fn the_editor_settings_name_comes_right_after_open_with() {
    let _guard = english();
    let mut c = ctx();
    c.editor_path = "C:\\Tools\\Code.exe".into();
    c.editor_name = "Code".into();
    let menu = item_menu(&[text("a.txt")], &c);
    assert_eq!(&top(&menu)[..4], ["Open", "Open with…", "Open with Code", "Quick Look"]);
}

#[test]
fn a_folder_leads_with_open_a_tab_the_side_by_side_view_and_a_terminal() {
    let _guard = english();
    let menu = item_menu(&[folder("C:\\x", "docs")], &ctx());
    assert_eq!(
        top(&menu),
        [
            "Open",
            "Open in new tab",
            "Open side by side",
            "Open in Terminal",
            "Move or copy to>",
            "Compress to>",
            "More>",
            "Properties",
            "Show more options",
        ]
    );
    let more = labels(submenu(&menu, "More"));
    for want in [
        "Quick Look",
        "Open in new window",
        "Show in File Explorer",
        "Search here",
    ] {
        assert!(more.contains(&want.to_string()), "{want} in {more:?}");
    }
}

/// Several items are put in a new folder from the menu itself. For one the row is under More.
#[test]
fn a_new_folder_for_the_items_is_among_the_rows_of_several_and_in_more_for_one() {
    let _guard = english();
    let row = "Put in a new folder";
    let both = [text("a.txt"), folder("C:\\x", "docs")];
    let menu = item_menu(&both, &ctx());
    in_order(&top(&menu), &["Move or copy to>", row, "Compress to>"]);
    let gather = find(&menu, row).expect("the row");
    let items = both.as_slice().into();
    assert_eq!(gather.run, Run::Ask(MenuEvent::PutInNewFolder { items }));
    assert_eq!((gather.disabled, gather.hint.as_deref()), (false, Some("F7")));
    for one in both {
        let menu = item_menu(std::slice::from_ref(&one), &ctx());
        assert!(!top(&menu).contains(&row.to_string()));
        let gather = find(submenu(&menu, "More"), row).expect("More has it");
        assert_eq!(gather.run, Run::Ask(MenuEvent::PutInNewFolder { items: [one].into() }));
    }
}

#[test]
fn everything_is_taken_out_of_one_folder_that_has_something_in_it() {
    let _guard = english();
    let apart = |folder: &FileEntry| ItemCtx {
        comes_apart: Some(folder.clone()),
        ..ctx()
    };
    let docs = folder("C:\\x", "docs");
    let row = "Take everything out of “docs”";
    let menu = item_menu(std::slice::from_ref(&docs), &apart(&docs));
    in_order(&top(&menu), &["Move or copy to>", row, "Compress to>"]);
    let take_out = Run::Ask(MenuEvent::TakeOut { folder: docs.clone() });
    assert_eq!(find(&menu, row).map(|e| &e.run), Some(&take_out));
    // A long name is shortened in the row, and whole in what is said of it.
    let long = folder("C:\\x", "Holiday pictures of the whole family");
    let menu = item_menu(std::slice::from_ref(&long), &apart(&long));
    let entry = menu.iter().find_map(|node| match node {
        Node::Item(entry) if entry.label.starts_with("Take everything out of") => Some(entry),
        _ => None,
    });
    let entry = entry.expect("the row");
    assert!(entry.label.chars().count() < entry.words().chars().count());
    assert_eq!(
        entry.words().as_ref(),
        format!("Take everything out of “{}”", long.name)
    );

    // Only a count that has finished says that nothing is in it.
    let mut c = apart(&docs);
    for (done, files, is_there) in [(true, 0, false), (true, 1, true), (false, 0, true)] {
        let inside = Inside {
            files,
            folders: 0,
            bytes: 0,
            junk: 0,
            done,
            from_index: false,
        };
        c.probed = Some(Probed {
            inside: Some(inside),
            ..Probed::default()
        });
        let menu = item_menu(std::slice::from_ref(&docs), &c);
        assert_eq!(find(&menu, row).is_some(), is_there, "{inside:?}");
    }
    assert!(find(&item_menu(&[docs], &ctx()), row).is_none(), "the explorer says no");
}

#[test]
fn what_puts_items_in_a_folder_or_takes_them_out_says_why_it_cant() {
    let _guard = english();
    let c = ItemCtx {
        comes_apart: Some(folder("C:\\x", "docs")),
        ..ctx()
    };
    let rows = ["Put in a new folder", "Take everything out of “docs”"];
    let docs = |attrs: u32| with_attrs(folder("C:\\x", "docs"), attrs);
    let why = |entry: FileEntry, c: &ItemCtx| {
        let menu = item_menu(&[entry], c);
        rows.map(|row| find(&menu, row).and_then(|e| e.why_not.as_ref().map(ToString::to_string)))
    };
    let said = |why: &str| [Some(why.to_string()), Some(why.to_string())];
    let in_archive = ItemCtx {
        archive: Some(an_archive()),
        ..c.clone()
    };
    assert_eq!(
        why(docs(attr::IN_ARCHIVE), &in_archive),
        said("Nothing changes inside an archive")
    );
    assert_eq!(why(docs(attr::CLOSED), &c), said("Windows keeps this folder closed"));
    let found = ItemCtx {
        find: true,
        ..c.clone()
    };
    assert_eq!(why(docs(0), &found), said("Not while a search's results are shown"));
    // Recent and the Gallery show items of many folders, and none that is changed there.
    for place in [glint_model::paths::RECENT, glint_model::paths::GALLERY] {
        let listed = ItemCtx {
            folder: place.into(),
            ..ctx()
        };
        assert!(
            find(&item_menu(&[text("a.txt")], &listed), rows[0]).is_none(),
            "{place}"
        );
    }
}

#[test]
fn an_archive_has_extract_here_right_after_open_and_its_app_after_that() {
    let _guard = english();
    let menu = item_menu(&[text("pack.zip")], &ctx());
    let rows = top(&menu);
    assert_eq!(&rows[..4], ["Open", "Extract here", "Open with its app", "Quick Look"]);
    // The tab and the app picker are one More away.
    let more = labels(submenu(&menu, "More"));
    assert!(more.contains(&"Open in new tab".to_string()) && more.contains(&"Open with…".to_string()));
    // Once extracted, its folder is next to Open.
    let mut c = ctx();
    c.probed = Some(Probed {
        extracted: Some(Some("C:\\x\\pack".into())),
        ..Probed::default()
    });
    let rows = top(&item_menu(&[text("pack.zip")], &c));
    assert_eq!(&rows[..3], ["Open", "Open extracted folder", "Extract here"]);
}

/// [#233](https://github.com/shadijhade/glint/issues/233)
#[test]
fn where_its_app_opens_an_archive_glint_is_the_other_way() {
    let _guard = english();
    let mut c = ctx();
    c.archives.in_their_app = true;
    c.probed = Some(Probed {
        opens_with: Some("7-Zip".into()),
        ..Probed::default()
    });
    let menu = item_menu(&[text("pack.zip")], &c);
    let rows = top(&menu);
    assert_eq!(
        &rows[..4],
        ["Open in 7-Zip", "Extract here", "Open like a folder", "Quick Look"]
    );
    assert!(find(&menu, "Open with its app").is_none(), "Open does that");
}

/// The row that runs Open, whatever its label.
fn open_row(nodes: &[Node]) -> &Entry {
    nodes
        .iter()
        .find_map(|node| match node {
            Node::Item(e) if e.run == Run::Command(Command::Open) => Some(e),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no Open row in {:?}", labels(nodes)))
}

/// The menu's facts with Windows known to open the one item in `app`.
fn opens_in(app: &str) -> ItemCtx {
    ItemCtx {
        probed: Some(Probed {
            opens_with: Some(app.into()),
            ..Probed::default()
        }),
        ..ctx()
    }
}

#[test]
fn open_names_the_app_a_file_opens_in_and_says_open_where_glint_opens_it() {
    let _guard = english();
    let open = open_row(&item_menu(&[text("notes.txt")], &opens_in("Notepad"))).clone();
    assert_eq!(open.label, "Open in Notepad");
    assert_eq!(open.hint.as_deref(), Some("Enter"), "Enter still opens it");
    assert_eq!(
        open_row(&item_menu(&[text("notes.txt")], &ctx())).label,
        "Open",
        "the app isn't known"
    );
    // Glint opens folders and archives itself and mounts disk images; a program runs, a shortcut opens its target.
    for item in [
        folder("C:\\x", "docs"),
        text("pack.zip"),
        text("os.iso"),
        text("setup.exe"),
        text("docs.lnk"),
    ] {
        let menu = item_menu(std::slice::from_ref(&item), &opens_in("Notepad"));
        assert_eq!(open_row(&menu).label, "Open", "{}", item.name);
    }
    // A file in an archive is taken out before an app gets it.
    let mut inside = opens_in("Notepad");
    inside.archive = Some(an_archive());
    let menu = item_menu(&[with_attrs(text("notes.txt"), attr::IN_ARCHIVE)], &inside);
    assert_eq!(open_row(&menu).label, "Open");
    let two = item_menu(&[text("a.txt"), text("b.txt")], &opens_in("Notepad"));
    assert_eq!(open_row(&two).label, "Open 2 items");
}

#[test]
fn the_count_in_a_rows_words_is_grouped_as_the_interface_groups_numbers() {
    let _guard = english();
    let many: Vec<_> = (0..12_345).map(|i| text(&format!("{i}.txt"))).collect();
    let menu = item_menu(&many, &ctx());
    let n = glint_model::format::format_count(12_345);
    assert_eq!(open_row(&menu).label, format!("Open {n} items"));
    assert!(
        find(&menu, &format!("Rename {n} items…")).is_some(),
        "{:?}",
        labels(&menu)
    );
}

#[test]
fn an_arabic_app_name_in_the_open_row_reads_as_its_own_right_to_left_run() {
    let _guard = english();
    let menu = item_menu(&[text("notes.txt")], &opens_in("المفكرة"));
    assert_eq!(open_row(&menu).label, "Open in \u{2067}المفكرة\u{2069}");
}

#[test]
fn a_program_has_its_own_section_and_a_download_can_be_unblocked() {
    let _guard = english();
    let exe = item_menu(&[text("setup.exe")], &ctx());
    assert!(labels(&exe).contains(&"# Program".to_string()));
    assert!(find(&exe, "Run as administrator").is_some());
    // Windows marked a file as downloaded: it can be unblocked.
    let (doc, picture) = (text("report.docx"), text("a.jpg"));
    let c = ItemCtx {
        blocked: vec![doc.path.clone(), picture.path.clone()],
        ..ctx()
    };
    assert!(find(&item_menu(&[doc], &c), "Unblock").is_some());
    assert!(find(&item_menu(&[picture], &c), "Unblock").is_some());
}

#[test]
fn each_kind_gets_a_heading_and_its_most_used_rows() {
    let _guard = english();
    let picture = item_menu(&[text("a.jpg")], &ctx());
    assert!(labels(&picture).contains(&"# Picture".to_string()));
    assert!(top(&picture).contains(&"Rotate right".to_string()));
    let iso = item_menu(&[text("os.iso")], &ctx());
    assert!(labels(&iso).contains(&"# Disk image".to_string()));
    assert!(top(&iso).contains(&"Mount".to_string()));
    // A text file has no kind section at all.
    let plain = labels(&item_menu(&[text("a.txt")], &ctx()));
    assert!(!plain.iter().any(|l| l.starts_with("# ")), "{plain:?}");
}

#[test]
fn nothing_the_old_menus_had_for_these_kinds_is_lost() {
    let _guard = english();
    let common = [
        "cmd:cut",
        "cmd:copy",
        "cmd:rename",
        "cmd:copy-path",
        "cmd:delete",
        "do:share",
        "cmd:open",
        "cmd:quick-look",
        "do:copy-to-choose",
        "do:move-to-choose",
        // No row has `do:tags` now: the dots and Marks have replaced the colors.
        "do:edit-tags",
        "do:compress:zip",
        "do:compress:7z",
        "do:compress:tar-zst",
        "do:compress-with-password",
        "do:reveal-in-file-explorer",
        "do:previous-versions",
        "do:batch-rename-folder",
        "task:windows-menu",
        "cmd:properties",
    ];
    let wanted: Vec<(Vec<FileEntry>, Vec<&str>)> = vec![
        (
            vec![text("a.jpg")],
            vec![
                "task:open-with",
                "do:x-ray",
                "do:copy-text-in",
                "do:set-wallpaper",
                "do:rotate:right",
                "do:rotate:left",
            ],
        ),
        (vec![text("setup.exe")], vec!["task:run-as-admin", "do:x-ray"]),
        (vec![text("a.txt")], vec!["task:open-with", "do:x-ray"]),
        (
            vec![text("pack.zip")],
            vec![
                "do:extract-here",
                "do:open-with-its-app",
                "task:open-in-new-tabs",
                "task:open-with",
            ],
        ),
        (
            vec![folder("C:\\x", "docs")],
            vec![
                "do:paste-into",
                "task:pin-items",
                "task:open-in-new-tabs",
                "task:open-side-by-side",
                "task:open-terminal",
                "do:open-in-new-window",
                "do:search-text",
                "do:timeline",
                "do:cleanup",
            ],
        ),
    ];
    for (targets, extra) in wanted {
        let menu = item_menu(&targets, &ctx());
        let have = keys(&menu);
        for key in common.iter().chain(extra.iter()) {
            // Paste into is a folder's, Share a file's (Windows' Share takes files); the rest are every item's.
            if (*key == "do:paste-into" && !targets[0].dir) || (*key == "do:share" && targets[0].dir) {
                continue;
            }
            assert!(
                have.iter().any(|k| k == key),
                "{} lost {key}: {have:?}",
                targets[0].name
            );
        }
    }
}

#[test]
fn two_files_of_one_kind_and_a_mix_show_what_applies_to_them() {
    let _guard = english();
    let menu = item_menu(&[text("a.jpg"), text("b.png")], &ctx());
    let all = labels(&menu);
    assert!(all.contains(&"# Pictures".to_string()));
    assert!(find(&menu, "Rotate right").is_some());
    assert!(find(&menu, "Set as desktop background").is_none());
    assert!(find(&menu, "Rename 2 items…").is_some());
    let mixed = item_menu(&[text("a.jpg"), text("b.mp4")], &ctx());
    assert!(labels(&mixed).contains(&"# Picture".to_string()) && find(&mixed, "Rotate right").is_some());
}

/// What was copied goes into every one of them.
#[test]
fn several_folders_are_pasted_into_from_their_strip() {
    let _guard = english();
    let into = |targets: &[FileEntry]| {
        let menu = item_menu(targets, &ctx());
        find(&menu, "Paste into each selected folder").map(|e| e.run.clone())
    };
    let two = ["a", "b"].map(|name| folder("C:\\x", name));
    let folders = two.each_ref().map(|e| e.path.clone()).to_vec();
    assert_eq!(into(&two), Some(Run::Ask(MenuEvent::PasteIntoEach { folders })));
    assert_eq!(into(&two[..1]), None, "one has a row of its own");
    assert_eq!(into(&[folder("C:\\x", "a"), text("b.txt")]), None);
}

#[test]
fn in_search_results_recent_and_the_gallery_open_file_location_follows_open() {
    let _guard = english();
    let mut c = ctx();
    c.find = true;
    let rows = top(&item_menu(&[text("a.txt")], &c));
    assert_eq!(&rows[..2], ["Open", "Open file location"]);
    let mut c = ctx();
    c.folder = glint_model::paths::RECENT.into();
    let rows = top(&item_menu(&[text("a.txt")], &c));
    assert_eq!(&rows[..3], ["Open", "Open file location", "Remove from Recent"]);
}

#[test]
fn the_rows_that_open_or_show_an_item_carry_its_exact_path() {
    let _guard = english();
    let odd = path_with_unit("C:\\x\\", 0xD800, ".txt");
    let entry = file_at(&odd, 100, 0);
    let mut c = ctx();
    c.editor_path = "C:\\Tools\\Code.exe".into();
    c.editor_name = "Code".into();
    let menu = item_menu(std::slice::from_ref(&entry), &c);
    let run = |nodes: &[Node], label: &str| find(nodes, label).map(|e| e.run.clone());
    assert_eq!(run(&menu, "Open with…"), Some(Run::Do(Task::OpenWith(odd.clone()))));
    assert_eq!(
        run(&menu, "Open with Code"),
        Some(Run::Ask(MenuEvent::OpenWithEditor {
            path: odd.clone(),
            editor: "C:\\Tools\\Code.exe".into(),
            extract_first: false,
        }))
    );
    assert_eq!(
        run(&menu, "Show in File Explorer"),
        Some(Run::Ask(MenuEvent::RevealInFileExplorer {
            paths: [odd.clone()].into()
        }))
    );
    c.find = true;
    let found = item_menu(std::slice::from_ref(&entry), &c);
    assert_eq!(
        run(&found, "Open file location"),
        Some(Run::Ask(MenuEvent::OpenFileLocation { path: odd }))
    );
}

#[test]
fn pictures_go_behind_glints_own_window_from_more_one_or_several_that_take_turns() {
    let _guard = english();
    let run = |nodes: &[Node], label: &str| find(nodes, label).map(|e| e.run.clone());
    // A GIF too: Windows' desktop takes fewer kinds than Glint shows.
    let one = item_menu(&[text("a.gif")], &ctx());
    assert_eq!(
        run(submenu(&one, "More"), "Set as Glint's wallpaper"),
        Some(Run::Ask(MenuEvent::SetOwnWallpaper {
            paths: [text("a.gif").path].into()
        }))
    );
    assert!(find(&one, "Set as Glint's wallpapers").is_none());
    let two = item_menu(&[text("a.jpg"), text("b.webp")], &ctx());
    assert_eq!(
        run(submenu(&two, "More"), "Set as Glint's wallpapers"),
        Some(Run::Ask(MenuEvent::SetOwnWallpaper {
            paths: [text("a.jpg").path, text("b.webp").path].into()
        }))
    );
    assert!(find(&two, "Set as Glint's wallpaper").is_none());
    // Not for what isn't a picture, a mix, a folder, or a picture that would be downloaded each time it comes.
    let away = with_attrs(text("a.png"), attr::RECALL_ON_DATA_ACCESS);
    for others in [
        vec![text("a.txt")],
        vec![text("a.jpg"), text("b.txt")],
        vec![folder("C:\\x", "Photos")],
        vec![away],
    ] {
        let menu = item_menu(&others, &ctx());
        for label in ["Set as Glint's wallpaper", "Set as Glint's wallpapers"] {
            assert!(find(&menu, label).is_none(), "{}: {label}", others[0].name);
        }
    }
}

#[test]
fn the_rows_for_a_picture_carry_its_exact_path() {
    let _guard = english();
    let run = |nodes: &[Node], label: &str| find(nodes, label).map(|e| e.run.clone());
    let picture = path_with_unit("C:\\x\\pic", 0xD800, ".jpg");
    let menu = item_menu(&[file_at(&picture, 100, 0)], &ctx());
    assert_eq!(
        run(&menu, "Set as desktop background"),
        Some(Run::Ask(MenuEvent::SetWallpaper { path: picture.clone() }))
    );
    assert_eq!(
        run(&menu, "Rotate right"),
        Some(Run::Ask(MenuEvent::Rotate {
            paths: [picture.clone()].into(),
            turn: QuarterTurn::Clockwise
        }))
    );
    assert_eq!(
        run(&menu, "Rotate left"),
        Some(Run::Ask(MenuEvent::Rotate {
            paths: [picture].into(),
            turn: QuarterTurn::Counterclockwise
        }))
    );
}

#[test]
fn the_rows_for_an_image_and_an_archive_carry_their_exact_paths() {
    let _guard = english();
    let run = |nodes: &[Node], label: &str| find(nodes, label).map(|e| e.run.clone());
    let image = path_with_unit("C:\\x\\disc", 0xD800, ".iso");
    let menu = item_menu(&[file_at(&image, 100, 0)], &ctx());
    assert_eq!(run(&menu, "Mount"), Some(Run::Ask(MenuEvent::Mount { path: image })));
    let zip = path_with_unit("C:\\x\\pack", 0xDC00, ".zip");
    let menu = item_menu(&[file_at(&zip, 100, 0)], &ctx());
    assert_eq!(
        run(&menu, "Extract here"),
        Some(Run::Ask(MenuEvent::ExtractHere { path: zip }))
    );
}

#[test]
fn inside_an_archive_rows_that_cant_apply_are_absent_and_read_only_ones_are_greyed() {
    let _guard = english();
    let inside = with_attrs(text("a.jpg"), attr::IN_ARCHIVE);
    let mut c = ctx();
    c.archive = Some(an_archive());
    let menu = item_menu(&[inside], &c);
    for gone in ["Rotate right", "Convert picture…", "Share…", "Move or copy to>"] {
        assert!(
            !labels(&menu).contains(&gone.to_string()) && find(&menu, gone).is_none(),
            "{gone}"
        );
    }
    assert_eq!(find(&menu, "Cut").map(|e| e.disabled), Some(true));
}

#[test]
fn the_folders_view_sort_and_group_rows_dispatch_what_the_dock_and_the_header_do() {
    let _guard = english();
    let c = FolderCtx {
        view: Some(FolderView::default()),
        ..FolderCtx::default()
    };
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    let all = top(&menu);
    let at = |label: &str| {
        all.iter()
            .position(|l| l == label)
            .unwrap_or_else(|| panic!("{label} in {all:?}"))
    };
    assert!(at("New folder") < at("New>") && at("New>") < at("Select all"));
    assert!(at("Select all") < at("View>") && at("View>") < at("Sort by>") && at("Sort by>") < at("Group by>"));
    assert!(at("Group by>") < at("Open in Terminal") && at("Open in Terminal") < at("Search here"));
    assert!(at("Folder sizes") < at("More>") && at("More>") < at("Properties"));
    let view = submenu(&menu, "View");
    let run = |nodes: &[Node], label: &str| find(nodes, label).map(|e| e.run.clone());
    assert_eq!(run(view, "List"), Some(Run::Command(Command::ListView)));
    assert_eq!(
        run(view, "Grid, with thumbnails"),
        Some(Run::Command(Command::GridView))
    );
    assert_eq!(run(view, "Photos"), Some(Run::Command(Command::PhotosView)));
    assert_eq!(run(view, "Columns"), Some(Run::Command(Command::ColumnsView)));
    assert_eq!(
        run(view, "Show hidden items"),
        Some(Run::Command(Command::ToggleHidden))
    );
    assert_eq!(run(view, "Preview pane"), Some(Run::Command(Command::TogglePreview)));
    assert_eq!(find(view, "List").and_then(|e| e.check), Some(true));
    assert_eq!(find(view, "Preview pane").and_then(|e| e.check), Some(true));
    // Tile sizes only matter in the grid.
    assert!(find(view, "Larger tiles").is_none());
    let sort = submenu(&menu, "Sort by");
    assert_eq!(run(sort, "Size"), Some(Run::Do(Task::SortBy(SortKey::Size))));
    assert_eq!(run(sort, "Descending"), Some(Run::Do(Task::SortOrder { desc: true })));
    assert_eq!(find(sort, "Name").and_then(|e| e.check), Some(true));
    assert_eq!(find(sort, "Ascending").and_then(|e| e.check), Some(true));
    assert!(find(sort, "Width").is_none(), "there are no pictures");
    assert!(find(sort, "Size on disk").is_none(), "Settings doesn't have it said");
    let places = [
        ("Folders first", FoldersAt::First),
        ("Files first", FoldersAt::Last),
        ("Mixed", FoldersAt::Among),
    ];
    for (label, at) in places {
        assert_eq!(run(sort, label), Some(Run::Do(Task::FoldersAt(at))));
        let is_ticked = find(sort, label).and_then(|e| e.check);
        assert_eq!(is_ticked, Some(at == FoldersAt::First), "{label}");
    }
    let group = submenu(&menu, "Group by");
    assert_eq!(
        run(group, "Kind"),
        Some(Run::Do(Task::GroupBy(glint_model::groups::GroupBy::Kind)))
    );
    // The grid adds its tile sizes, and pictures what they can be sorted by.
    let mut grid = c;
    if let Some(v) = &mut grid.view {
        v.look.view = glint_model::store::ViewMode::Grid;
        v.look.media_sorts = &[SortKey::Dimensions, SortKey::Width, SortKey::Height];
        v.look.sort.key = SortKey::Height;
        v.look.on_disk = true;
    }
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &grid);
    let view = submenu(&menu, "View");
    assert_eq!(run(view, "Larger tiles"), Some(Run::Command(Command::GridLarger)));
    assert_eq!(
        run(view, "Small"),
        Some(Run::Do(Task::TileSize(glint_model::grid::TileSize::Small)))
    );
    let sort = submenu(&menu, "Sort by");
    assert_eq!(run(sort, "Width"), Some(Run::Do(Task::SortBy(SortKey::Width))));
    assert_eq!(run(sort, "Size on disk"), Some(Run::Do(Task::SortBy(SortKey::OnDisk))));
    let ticked = ["Dimensions", "Width", "Height"].map(|label| find(sort, label).and_then(|e| e.check));
    assert_eq!(ticked, [Some(false), Some(false), Some(true)]);
    // The Gallery has no folders.
    if let Some(v) = &mut grid.view {
        v.look.folders_at = None;
    }
    let menu = folder_menu(&Location::Place(Place::Gallery), true, &grid);
    let sort = submenu(&menu, "Sort by");
    assert!(find(sort, "Size").is_some());
    assert!(places.iter().all(|(label, _)| find(sort, label).is_none()));
}

#[test]
fn the_folder_menu_keeps_the_rows_the_old_one_had_somewhere() {
    let _guard = english();
    let mut c = FolderCtx {
        view: Some(FolderView::default()),
        files_on_clipboard: true,
        ..FolderCtx::default()
    };
    c.data.undo = Some(crate::explorer::UndoWhat::Copy(1));
    c.data.redo = Some(crate::explorer::UndoWhat::Move(1));
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    let have = keys(&menu);
    for key in [
        "cmd:paste",
        "cmd:undo",
        "cmd:redo",
        "task:toggle-pin",
        "cmd:refresh",
        "cmd:new-folder",
        "do:new-text-document",
        "do:paste-queued",
        "do:paste-as-link",
        "cmd:select-all",
        "do:folder-sizes",
        "do:search-text",
        "do:timeline",
        "do:time-machine",
        "do:history",
        "do:cleanup",
        "task:open-in-file-explorer",
        "task:open-terminal",
        "task:show-properties",
    ] {
        assert!(have.iter().any(|k| k == key), "lost {key}: {have:?}");
    }
    // Paste is a row of its own only while there is something to paste.
    assert!(top(&menu).contains(&"Paste".to_string()));
    let empty = folder_menu(
        &Location::from_path("C:\\x"),
        true,
        &FolderCtx {
            view: Some(FolderView::default()),
            ..FolderCtx::default()
        },
    );
    assert!(!top(&empty).contains(&"Paste".to_string()));
    // A sidebar place follows the same order, without the view's choices.
    let place = top(&folder_menu(
        &Location::from_path("C:\\x\\docs"),
        false,
        &FolderCtx::default(),
    ));
    assert_eq!(
        place,
        [
            "Open",
            "Open in new tab",
            "Open in Terminal",
            "Search here",
            "Disk usage",
            "Clean up…",
            "More>",
            "Properties",
            "Show more options",
        ]
    );
}

/// The folder menu's facts for the folder shown, with `view` as its view knows it.
fn shown(view: FolderView) -> FolderCtx {
    FolderCtx {
        view: Some(view),
        ..FolderCtx::default()
    }
}

/// Why the menu's Clean up row is greyed, or its own words when it isn't.
fn clean_up_reason(nodes: &[Node]) -> Option<String> {
    find(nodes, "Clean up…").map(|e| {
        assert!(e.why_not.is_none() || e.disabled, "a reason comes with being greyed");
        e.why_not
            .as_ref()
            .map_or_else(|| "offered".to_string(), ToString::to_string)
    })
}

#[test]
fn clean_up_is_a_top_level_row_of_a_folders_menu_and_says_why_it_cant_run() {
    let _guard = english();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    // A folder on a disk: offered at the top level, once, and not under More.
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &shown(FolderView::default()));
    assert_eq!(clean_up_reason(&menu).as_deref(), Some("offered"));
    assert_eq!(
        find(&menu, "Clean up…").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::Cleanup { folder: "C:\\x".into() }))
    );
    assert!(find(submenu(&menu, "More"), "Clean up…").is_none(), "not twice");
    // An archive, a folder Windows keeps closed, Windows' own folder: greyed, saying why.
    let archive = FolderView {
        archive: Some(an_archive()),
        ..FolderView::default()
    };
    let menu = folder_menu(&Location::parse("C:\\x\\pack.zip\\inner"), true, &shown(archive));
    assert_eq!(
        clean_up_reason(&menu).as_deref(),
        Some("Nothing changes inside an archive")
    );
    let closed = FolderView {
        no_access: Some(crate::explorer::NoAccess::default()),
        ..FolderView::default()
    };
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &shown(closed));
    assert_eq!(
        clean_up_reason(&menu).as_deref(),
        Some("Windows keeps this folder closed")
    );
    let menu = folder_menu(
        &Location::from_path(format!("{windows}\\System32")),
        true,
        &shown(FolderView::default()),
    );
    assert_eq!(
        clean_up_reason(&menu).as_deref(),
        Some("Clean up doesn't look in Windows' own folder or the Recycle Bin")
    );
    // A place is no folder: greyed with its reason (This PC and the Recycle Bin have menus of their own).
    let menu = folder_menu(
        &Location::from_path(glint_model::paths::RECENT),
        false,
        &FolderCtx::default(),
    );
    assert_eq!(
        clean_up_reason(&menu).as_deref(),
        Some("Clean up works on folders on a disk")
    );
    for place in [Location::default(), Location::parse(glint_model::paths::RECYCLE_BIN)] {
        assert!(find(&folder_menu(&place, true, &shown(FolderView::default())), "Clean up…").is_none());
    }
}

/// Recent and the Gallery show items of many folders: what needs one folder isn't offered there.
#[test]
fn a_place_that_is_no_folder_offers_nothing_that_needs_one() {
    let _guard = english();
    let c = FolderCtx {
        files_on_clipboard: true,
        ..shown(FolderView::default())
    };
    let needs_a_folder = [
        "New folder",
        "Paste",
        "Copy path",
        "Open in Terminal",
        "Folder sizes",
        "Disk usage",
        "Properties",
        "Paste with the copy queue",
        "Paste as link",
        "Time Machine scrubber",
        "Moved and deleted here",
        "Recent changes",
    ];
    let offered = |place: &str, rows: &[&str]| -> Vec<String> {
        let menu = folder_menu(&Location::parse(place), true, &c);
        let there = |row: &&str| find(&menu, row).is_some();
        rows.iter().filter(|row| there(row)).map(ToString::to_string).collect()
    };
    assert_eq!(offered("C:\\x", &needs_a_folder), needs_a_folder);
    for place in [glint_model::paths::RECENT, glint_model::paths::GALLERY] {
        assert_eq!(offered(place, &needs_a_folder), Vec::<String>::new(), "{place}");
        let stays = [
            "Refresh",
            "Select all",
            "Search here",
            "Pin to sidebar",
            "Open in File Explorer",
        ];
        assert_eq!(offered(place, &stays), stays, "{place}");
        let menu = labels(&folder_menu(&Location::parse(place), true, &c));
        assert!(!menu.contains(&"New".to_string()), "{menu:?}");
    }
}

#[test]
fn an_items_clean_up_is_in_more_for_a_folder_and_says_why_it_cant_run() {
    let _guard = english();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let docs = folder("C:\\x", "docs");
    let menu = item_menu(std::slice::from_ref(&docs), &ctx());
    assert!(!top(&menu).contains(&"Clean up…".to_string()), "More holds it");
    let row = find(submenu(&menu, "More"), "Clean up…").expect("a folder's row");
    assert!(!row.disabled && row.why_not.is_none());
    assert_eq!(
        row.run,
        Run::Ask(MenuEvent::Cleanup {
            folder: "C:\\x\\docs".into()
        })
    );
    // A file is nothing to clean, and says no row.
    assert!(find(&item_menu(&[text("a.txt")], &ctx()), "Clean up…").is_none());
    // A folder in an archive, in a closed folder, or Windows' own: greyed, saying why.
    let mut c = ctx();
    c.archive = Some(an_archive());
    let inside = with_attrs(folder("C:\\x", "docs"), attr::IN_ARCHIVE);
    let menu = item_menu(&[inside], &c);
    assert_eq!(
        find(&menu, "Clean up…").and_then(|e| e.why_not.as_deref()),
        Some("Nothing changes inside an archive")
    );
    let shut = with_attrs(folder("C:\\x", "docs"), attr::CLOSED);
    let menu = item_menu(&[shut], &ctx());
    assert_eq!(
        find(&menu, "Clean up…").and_then(|e| e.why_not.as_deref()),
        Some("Windows keeps this folder closed")
    );
    let menu = item_menu(&[folder(&windows, "System32")], &ctx());
    assert_eq!(
        find(&menu, "Clean up…").and_then(|e| e.why_not.as_deref()),
        Some("Clean up doesn't look in Windows' own folder or the Recycle Bin")
    );
}

#[test]
fn typing_finds_rows_inside_more_and_ren_finds_rename_first() {
    let _guard = english();
    let menu = item_menu(&[text("a.jpg")], &ctx());
    let found = filter::matches(&menu, "ren");
    assert_eq!(
        found.first().map(|f| f.entry.label.to_string()).as_deref(),
        Some("Rename"),
        "{found:?}"
    );
    let found = filter::matches(&menu, "x-ray");
    assert!(
        found.iter().any(|f| f.entry.label == "File X-Ray"),
        "a row under More › Inspect & check is found"
    );
    let found = filter::matches(&menu, "rotate left");
    assert!(found.iter().any(|f| f.entry.label == "Rotate left"));
}

#[gpui_kit::test]
fn read_tags_fills_tags_marks_and_labels_from_what_the_rows_hold_and_reads_nothing_more(cx: &mut TestAppContext) {
    use crate::components::row_facts::{self, fake};
    use crate::explorer::tags::{self, Backend};
    use glint_model::marks::Marks;
    use std::sync::Arc;
    let _guard = crate::testing::lock();
    let red = Marks {
        label: Some("Red".into()),
        tags: vec!["Work".into()],
        comment: Some("note".into()),
    };
    let backend = fake::MarksBackend::with(&[("C:\\x\\f0000.jpg", red.clone())]);
    cx.update(crate::testing::init);
    let dynamic: Arc<dyn Backend> = backend.clone();
    let facts = cx.update(|cx| {
        tags::init_with(cx, dynamic);
        row_facts::init_with(cx, fake::Media::with(vec![]));
        row_facts::shared(cx)
    });
    facts.update(cx, |f, cx| f.ask_tags_of("dir:C:\\x", ["C:\\x\\f0000.jpg"], cx));
    fake::settle(cx, |_| backend.paths_read() == 1);
    fake::settle(cx, |cx| {
        facts.read_with(cx, |f, _| f.marks_of("dir:C:\\x", "C:\\x\\f0000.jpg").is_some())
    });
    let reads = backend.calls();
    let mut data = MenuData::default();
    cx.update(|cx| data.read_tags(cx, ["C:\\x\\f0000.jpg", "C:\\x\\f0001.jpg"]));
    assert_eq!(data.marks.get("c:\\x\\f0000.jpg"), Some(&red));
    assert_eq!(data.tags.get("c:\\x\\f0000.jpg"), Some(&vec!["Work".to_string()]));
    assert!(!data.marks.contains_key("c:\\x\\f0001.jpg"), "not read: left out");
    assert_eq!(data.labels, cx.update(|cx| crate::state::settings(cx).labels.clone()));
    assert_eq!(backend.calls(), reads, "opening a menu reads nothing");
}
