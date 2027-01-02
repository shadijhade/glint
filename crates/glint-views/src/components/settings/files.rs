//! Settings → Files, Preview, Copying and deleting, and Windows: what Glint starts with and what folders show, the preview
//! and Quick Look, who copies and moves, and where Glint stands in for File Explorer.

use super::SettingsView;
use super::widgets::{self, named, setting_row};
use crate::components::keyed::{keyed, keys_of};
use crate::components::tab_strip::Glyph;
use crate::explorer::same_item;
use crate::kit::prelude::*;
use crate::platform::pickers;
use crate::{actions, core_bridge, i18n, state, t, theme};
use glint_model::entries::FoldersAt;
use glint_model::grid::TILE_SIZES;
use glint_model::location::Location;
use glint_model::store::{GroupTitles, NewTabAt, PreviewPlace, Settings, StartFolder, ViewMode};
use std::path::{Path, PathBuf};

impl SettingsView {
    /// What Glint opens on.
    pub(super) fn starting(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = vec![
            Self::flag(
                "restore-tabs",
                t!("Reopen my tabs"),
                Some(t!("Each pane's tabs, as they were when the app closed")),
                s.startup.restore_tabs,
                |s, v| s.startup.restore_tabs = v,
                t,
            ),
            Self::choice(
                named(
                    "start-folder",
                    if s.startup.restore_tabs {
                        t!("Otherwise open")
                    } else {
                        t!("Open on start")
                    },
                    None,
                ),
                &s.start_folder,
                vec![
                    (StartFolder::Home, t!("Home")),
                    (StartFolder::Recent, t!("Recent")),
                    (StartFolder::ThisPc, t!("This PC")),
                    (StartFolder::Last, t!("Last folder")),
                    // For translators: Glint opens a folder that you pick when it starts.
                    (StartFolder::Picked, t!("Another folder")),
                ],
                |s, v| s.start_folder = v,
                t,
                cx,
            ),
        ];
        if s.start_folder == StartFolder::Picked {
            let row = PickedFolder {
                id: "start-folder",
                name: t!("Folder on start"),
                none: t!("None yet, so Home opens"),
                title: t!("A folder to open on start"),
                pick: |s, picked| s.picked_start_folder = picked.into(),
            };
            rows.push(row.over(&s.picked_start_folder, t, cx));
        }
        widgets::section("files", t!("When Glint starts"), None, rows, t)
    }

    /// What a folder lists, and how.
    pub(super) fn listing(s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        let mut rows = vec![
            Self::flag(
                "show-hidden",
                t!("Show hidden items"),
                Some(keyed(
                    "Files and folders Windows marks as hidden · {0}",
                    &[&actions::ToggleHidden],
                )),
                s.show_hidden,
                |s, v| s.show_hidden = v,
                t,
            ),
            Self::flag(
                "hide-extensions",
                t!("Hide file extensions"),
                Some(t!(
                    "Lists show report.pdf as report. Files of an unknown type and names that would mislead, such as invoice.pdf.exe, stay whole"
                )),
                s.naming.hides_extensions,
                |s, v| s.naming.hides_extensions = v,
                t,
            ),
            Self::choice(
                named(
                    "folders-at",
                    t!("Folders and files"),
                    s.folder.per_folder_views.then(|| {
                        t!("In every folder. Sort by, in a folder's right-click menu, changes it for that folder alone")
                    }),
                ),
                &s.folders_at,
                FoldersAt::ALL.map(|at| (at, i18n::translate(at.label()))).to_vec(),
                |s, v| s.folders_at = v,
                t,
                cx,
            ),
            Self::choice(
                named(
                    "folder-view",
                    t!("Folders open as"),
                    Some(if s.folder.per_folder_views {
                        t!("Another view you choose in a folder is for that folder alone")
                    } else {
                        t!("Another view you choose in a tab is for every folder in that tab")
                    }),
                ),
                &s.view,
                vec![
                    (ViewMode::List, t!("List")),
                    (ViewMode::Grid, t!("Grid")),
                    // For translators: a way to show a folder: its pictures and videos side by side, each in its own shape.
                    (ViewMode::Photos, t!("Photos")),
                    (ViewMode::Columns, t!("Columns")),
                ],
                |s, v| s.view = v,
                t,
                cx,
            ),
            Self::flag(
                "per-folder-views",
                t!("Each folder keeps its own view"),
                Some(t!(
                    "Its columns, sort, grouping and view, as you last set them there; until then, its kind's (a folder of pictures shows dimensions and when each was taken). Off, all folders are sorted alike, and a tab shows them all in the view you choose in it. Right-click the list's header for the columns"
                )),
                s.folder.per_folder_views,
                |s, v| s.folder.per_folder_views = v,
                t,
            ),
            Self::flag(
                "group-downloads",
                t!("Group Downloads by date"),
                Some(t!(
                    "Today, Yesterday, Earlier this week, as File Explorer does. Group by, in a folder's right-click menu, does it for any folder"
                )),
                s.list.group_downloads,
                |s, v| s.list.group_downloads = v,
                t,
            ),
            Self::group_titles(s, t, cx),
            Self::keep_columns(s, t),
        ];
        rows.extend(Self::rows_of_the_mouse(s, t));
        rows.extend(Self::rows_of_the_list(s, t));
        rows.push(Self::flag(
            "show-readme",
            t!("A folder's README above the list"),
            Some(t!("Its README.md, folded to its title until you open it")),
            s.folder.show_readme,
            |s, v| s.folder.show_readme = v,
            t,
        ));
        widgets::section("listing", t!("The list"), None, rows, t)
    }

    /// What the mouse does to folders, with or without files in it.
    fn rows_of_the_mouse(s: &Settings, t: &theme::Tokens) -> [AnyElement; 3] {
        [
            Self::flag(
                "hold-opens",
                t!("Hold the button to open"),
                Some(t!(
                    "Keep the left mouse button down on a file or folder for a second. Handy where double-clicks don't always work, which still open it too"
                )),
                s.list.hold_opens,
                |s, v| s.list.hold_opens = v,
                t,
            ),
            Self::flag(
                "double-click-up",
                t!("Double-click an empty part to go up"),
                Some(keyed(
                    "Beside the files, in the list and the grid. {0} does the same",
                    &[&actions::Up],
                )),
                s.list.double_click_up,
                |s, v| s.list.double_click_up = v,
                t,
            ),
            Self::flag(
                "drag-opens-folders",
                t!("Open folders under dragged files"),
                Some(t!(
                    "Files held over a folder for half a second open it, so you can drop them further in. Tabs, and folders in the sidebar and the address bar, open either way"
                )),
                s.drag.opens_folders,
                |s, v| s.drag.opens_folders = v,
                t,
            ),
        ]
    }

    /// How the titles over groups of files look.
    fn group_titles(s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        Self::choice(
            named(
                "group-titles",
                // For translators: how the titles over groups of files look, such as “Today” or “Images”.
                t!("Group titles"),
                Some(t!(
                    "How the titles over groups of files stand out, such as Today or Images"
                )),
            ),
            &s.list.group_titles,
            vec![
                (GroupTitles::Small, t!("Small")),
                // For translators: how a title is drawn: its words have the accent color.
                (GroupTitles::Accent, t!("In color")),
                // For translators: how a title is drawn: on a strip of color.
                (GroupTitles::Band, t!("On a band")),
            ],
            |s, v| s.list.group_titles = v,
            t,
            cx,
        )
    }

    /// Whether the list scrolls sideways where its columns don't fit.
    fn keep_columns(s: &Settings, t: &theme::Tokens) -> AnyElement {
        Self::flag(
            "keep-columns",
            t!("Keep all columns"),
            Some(t!(
                "Where they don't fit, the list scrolls sideways past the names, with Shift and the wheel, the arrow keys or the bar at its foot. Off, a narrow list leaves columns out"
            )),
            s.list.keep_columns,
            |s, v| s.list.keep_columns = v,
            t,
        )
    }

    /// What the list's rows show besides the names.
    fn rows_of_the_list(s: &Settings, t: &theme::Tokens) -> [AnyElement; 4] {
        [
            Self::flag(
                "list-thumbnails",
                t!("Thumbnails in the list"),
                Some(keyed(
                    "Pictures and videos show a small one in place of their type's icon. Programs and shortcuts show their own icon. The grid view ({0}) shows thumbnails for every file Windows has one of.",
                    &[&actions::GridView],
                )),
                s.preview.list_thumbnails,
                |s, v| s.preview.list_thumbnails = v,
                t,
            ),
            Self::flag(
                "list-stripes",
                t!("Stripes in the list"),
                Some(t!("A light shade on every other row")),
                s.list.stripes,
                |s, v| s.list.stripes = v,
                t,
            ),
            Self::flag(
                "size-on-disk",
                t!("Size on disk"),
                Some(t!(
                    "What files and folders really take up, beside their size: a column, a sort and a choice in the Disk usage map. Compressed files and files in the cloud can take up less"
                )),
                s.list.on_disk,
                Settings::say_on_disk,
                t,
            ),
            Self::flag(
                "network-sizes",
                t!("Folder sizes on the network"),
                Some(t!(
                    "Measured as you open a folder on another computer or a network drive. Glint reads everything in it for that, which can take a while. Leaving the folder stops it"
                )),
                s.list.network_sizes,
                |s, v| s.list.network_sizes = v,
                t,
            ),
        ]
    }

    /// The grid's tiles.
    pub(super) fn grid(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = vec![
            Self::choice(
                named(
                    "tile-size",
                    t!("Tile size in the grid"),
                    Some(keyed(
                        "In every tab, and for Photos too. Ctrl+wheel, {0} and {1} there change it for one tab.",
                        &[&actions::GridLarger, &actions::GridSmaller],
                    )),
                ),
                &s.tile_size,
                TILE_SIZES
                    .iter()
                    .map(|spec| (spec.size, i18n::translate(spec.label)))
                    .collect(),
                |s, v| s.tile_size = v,
                t,
                cx,
            ),
            Self::choice(
                named(
                    "zoom",
                    // For translators: the title of a setting: what turning the mouse wheel does while Ctrl is held.
                    t!("Ctrl+wheel changes"),
                    Some(t!(
                        "So does a pinch on a touchpad. The view that comes after the smallest tiles is the list"
                    )),
                ),
                &s.grid.zoom_keeps_view,
                vec![
                    // For translators: after “Ctrl+wheel changes”.
                    (false, t!("The size, then the view")),
                    (true, t!("Only the size")),
                ],
                |s, v| s.grid.zoom_keeps_view = v,
                t,
                cx,
            ),
            Self::flag(
                "tile-names",
                t!("Names in the grid"),
                Some(t!(
                    "Off, a picture stands alone and says its name while the pointer is on it. Folders and other files keep theirs, over the foot of the tile."
                )),
                s.grid.names,
                |s, v| s.grid.names = v,
                t,
            ),
            Self::flag(
                "folder-pictures",
                t!("Pictures on folders"),
                Some(t!(
                    "In the grid, the first pictures in a folder stand in its pocket, or its album's cover does."
                )),
                s.grid.folder_pictures,
                |s, v| s.grid.folder_pictures = v,
                t,
            ),
            Self::flag(
                "folder-pictures-in-front",
                t!("Larger pictures on folders"),
                Some(t!(
                    "They lie on the folder's front. Off, they stand in its pocket, which covers part of them. “Pictures on folders” has to be on."
                )),
                s.grid.pictures_in_front,
                |s, v| s.grid.pictures_in_front = v,
                t,
            ),
            Self::flag(
                "wide-folders",
                t!("Larger folders in the grid"),
                Some(t!(
                    "As wide as photos at every tile size, so the pictures on them are larger too. Off, they leave some room at their sides in smaller tiles."
                )),
                s.grid.wide_folders,
                |s, v| s.grid.wide_folders = v,
                t,
            ),
            Self::flag(
                "type-icons",
                t!("Type icons on thumbnails"),
                Some(t!(
                    "In the grid and Photos, a small icon in the corner of each thumbnail tells a picture from a video or a document."
                )),
                s.thumbnails.type_icons,
                |s, v| s.thumbnails.type_icons = v,
                t,
            ),
        ];
        widgets::section("grid", t!("The grid"), None, rows, t)
    }

    /// Whether folders have Windows' icons, and which files do.
    pub(super) fn file_icons(&self, s: &Settings, t: &theme::Tokens) -> AnyElement {
        let mut rows = vec![
            Self::flag(
                "windows-folder-icons",
                t!("Windows' icons for folders"),
                Some(t!(
                    "The ones File Explorer shows, with its own for Documents, Downloads and the like. They have no pictures on them and don't take the color of a label. A folder that was given an icon has that either way"
                )),
                s.windows_icons.folders,
                |s, v| s.windows_icons.folders = v,
                t,
            ),
            Self::flag(
                "windows-icons",
                t!("Windows' icons for files"),
                Some(t!(
                    "The ones File Explorer shows, from the programs that open the files. The types that have only a blank page in Windows keep Glint's"
                )),
                s.windows_icons.on,
                |s, v| s.windows_icons.on = v,
                t,
            ),
        ];
        if s.windows_icons.on {
            let words = div()
                .text_size(theme::size::XS)
                .text_start()
                .text_color(t.muted_foreground)
                .child(t!("Only for these types of files"));
            let types = col()
                .gap(space(3.))
                .p(space(4.))
                .child(words)
                .child(self.icon_types.clone());
            rows.push(types.into_any_element());
        }
        widgets::section("file-icons", t!("Icons of folders and files"), None, rows, t)
    }

    /// When the box for an item's name opens without F2.
    pub(super) fn renaming(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![
            Self::flag(
                "slow-click-renames",
                t!("Rename with a second click"),
                Some(t!(
                    "Click the name of the selected item to rename it, as in File Explorer. A double-click still opens it"
                )),
                s.naming.slow_click,
                |s, v| s.naming.slow_click = v,
                t,
            ),
            Self::flag(
                "name-new-archives",
                t!("Name a new archive right away"),
                Some(t!(
                    "Once it is made you can type its name, as with a new folder. Off, it is only selected"
                )),
                s.naming.new_archives,
                |s, v| s.naming.new_archives = v,
                t,
            ),
        ];
        widgets::section("renaming", t!("Renaming"), None, rows, t)
    }

    /// The sections of the sidebar whose places can be tiles.
    fn sidebar_tiles(s: &Settings, t: &theme::Tokens) -> [AnyElement; 4] {
        [
            widgets::switch_row(
                "sidebar-tiles",
                t!("Quick access as tiles"),
                Some(t!(
                    "Two places to a line in the sidebar. Off, one to a line, each opening its folders with its arrow"
                )),
                s.sidebar.sidebar_tiles,
                s.rail.opens_on_hover,
                |on, _, cx| state::update(cx, |s| s.sidebar.sidebar_tiles = on),
                t,
            )
            .into_any_element(),
            widgets::switch_row(
                "pinned-tiles",
                t!("Pinned as tiles"),
                None,
                s.pinned.tiles,
                s.rail.opens_on_hover,
                |on, _, cx| state::update(cx, |s| s.pinned.tiles = on),
                t,
            )
            .into_any_element(),
            widgets::switch_row(
                "this-pc-tiles",
                t!("Drives as tiles"),
                None,
                s.drive_tiles.this_pc,
                s.rail.opens_on_hover,
                |on, _, cx| state::update(cx, |s| s.drive_tiles.this_pc = on),
                t,
            )
            .into_any_element(),
            widgets::switch_row(
                "network-tiles",
                t!("Network as tiles"),
                None,
                s.drive_tiles.network,
                s.rail.opens_on_hover,
                |on, _, cx| state::update(cx, |s| s.drive_tiles.network = on),
                t,
            )
            .into_any_element(),
        ]
    }

    /// The sidebar's places, folders and tiles.
    pub(super) fn sidebar(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let mut rows = vec![
            Self::edit_sidebar(t),
            Self::explorers_pins(t),
            Self::flag(
                "sidebar-opens-on-hover",
                t!("Expand the sidebar on hover"),
                Some(t!(
                    "A strip of icons until the pointer is on it, so the files have more room. Quick access is a list then, and the preview is beside the files"
                )),
                s.rail.opens_on_hover,
                |s, v| s.rail.opens_on_hover = v,
                t,
            ),
            Self::flag(
                "folder-tree",
                t!("Folders in the sidebar"),
                Some(t!(
                    "Drives, Quick access and pinned folders open with their arrow to show the folders in them"
                )),
                s.sidebar.folder_tree,
                |s, v| s.sidebar.folder_tree = v,
                t,
            ),
            widgets::switch_row(
                "tree-click-opens",
                t!("Open the tree's folders with a click"),
                Some(t!(
                    "A click on a folder under a drive or a place in the sidebar goes to it. Off, a click shows the folders in it"
                )),
                s.tree.click_opens,
                !s.sidebar.folder_tree,
                |on, _, cx| state::update(cx, |s| s.tree.click_opens = on),
                t,
            )
            .into_any_element(),
            widgets::switch_row(
                "tree-follows",
                t!("Open the sidebar to the folder shown"),
                Some(t!(
                    "Its drive opens down to it as you go, as File Explorer's Expand to open folder"
                )),
                s.sidebar.tree_follows,
                !s.sidebar.folder_tree,
                |on, _, cx| state::update(cx, |s| s.sidebar.tree_follows = on),
                t,
            )
            .into_any_element(),
        ];
        rows.extend(Self::sidebar_tiles(s, t));
        rows.extend([
            widgets::switch_row(
                "sidebar-compact-footer",
                t!("Compact sidebar footer"),
                Some(t!(
                    "Show Plugins, Themes and Settings as icons side by side instead of labeled rows"
                )),
                s.rail.compact_footer,
                s.rail.opens_on_hover,
                |on, _, cx| state::update(cx, |s| s.rail.compact_footer = on),
                t,
            )
            .into_any_element(),
            Self::flag(
                "sidebar-clouds",
                t!("Cloud drives in the sidebar"),
                Some(t!(
                    "The folders of iCloud Drive, Google Drive and others on this PC, under This PC. A mirrored Google Drive is found only in your user folder"
                )),
                s.clouds.in_sidebar,
                |s, v| s.clouds.in_sidebar = v,
                t,
            ),
        ]);
        widgets::section("sidebar", t!("Sidebar"), None, rows, t)
    }

    /// The way to edit the sidebar, which happens in the sidebar itself.
    fn edit_sidebar(t: &theme::Tokens) -> AnyElement {
        let edit = widgets::button("edit-sidebar", t!("Edit sidebar"), Some(IconName::SlidersHorizontal)).on_click(
            |_, window, cx| {
                crate::dialogs::hand_over(Box::new(actions::EditSidebar), window, cx);
            },
        );
        setting_row(
            t!("What the sidebar shows"),
            Some(t!(
                "Hide sections, places, or footer buttons, and put them in another order"
            )),
            vec![edit.into_any_element()],
            t,
        )
    }

    /// The way to have what is pinned in File Explorer here too, which happens in the sidebar itself.
    fn explorers_pins(t: &theme::Tokens) -> AnyElement {
        let add = widgets::button("explorers-pins", t!("Add them"), Some(IconName::Pin)).on_click(|_, window, cx| {
            crate::dialogs::hand_over(Box::new(actions::AddExplorersPins), window, cx);
        });
        setting_row(
            t!("Folders pinned in File Explorer"),
            Some(t!("Pins them in the sidebar as well, after your own")),
            vec![add.into_any_element()],
            t,
        )
    }

    /// What a new tab opens, and what becomes of a folder's.
    pub(super) fn tabs(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = vec![Self::choice(
            named(
                "new-tabs-open",
                t!("New tabs open"),
                Some(keyed("With {0}, or the + beside the tabs", &[&actions::NewTab])),
            ),
            &s.tabs.opens_at,
            vec![
                // For translators: a new tab opens the folder that is open already.
                (NewTabAt::Here, t!("Same folder")),
                (NewTabAt::Home, t!("Home")),
                (NewTabAt::Recent, t!("Recent")),
                (NewTabAt::ThisPc, t!("This PC")),
                // For translators: a new tab opens a folder that you pick.
                (NewTabAt::Picked, t!("Another folder")),
            ],
            |s, v| s.tabs.opens_at = v,
            t,
            cx,
        )];
        if s.tabs.opens_at == NewTabAt::Picked {
            let row = PickedFolder {
                id: "new-tab-folder",
                name: t!("Folder for new tabs"),
                none: t!("None yet, so they open the same folder"),
                title: t!("A folder for new tabs"),
                pick: |s, picked| s.tabs.folder = picked.into(),
            };
            rows.push(row.over(&s.tabs.folder, t, cx));
        }
        rows.push(Self::flag(
            "new-tabs-in-front",
            t!("Switch to new tabs"),
            Some(t!(
                "A folder that you open in a new tab is shown at once. Off, its tab waits beside the one you are in"
            )),
            s.tabs.new_in_front,
            |s, v| s.tabs.new_in_front = v,
            t,
        ));
        widgets::section("tabs", t!("Tabs"), None, rows, t)
    }

    /// Folders side by side.
    pub(super) fn panes(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![Self::flag(
            "pane-paths",
            t!("A path over each pane"),
            Some(t!(
                "With folders side by side, each has its own line of folders to press, whichever one the keyboard is in"
            )),
            s.panes.paths,
            |s, v| s.panes.paths = v,
            t,
        )];
        widgets::section("panes", t!("Panes"), None, rows, t)
    }

    /// How labels and tags look, and what the sidebar's do.
    pub(super) fn label_signs(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![
            Self::flag(
                "mark-ribbons",
                t!("Tag icons instead of dots"),
                Some(t!(
                    "A small ribbon in the color of the label or the tag, in the sidebar, beside the files, in the menus and in the preview"
                )),
                s.marks.ribbons,
                |s, v| s.marks.ribbons = v,
                t,
            ),
            Self::flag(
                "mark-names",
                t!("Tag names in the grid"),
                Some(t!(
                    "Where a tile has room for it, each tag says its name beside its color"
                )),
                s.marks.names,
                |s, v| s.marks.names = v,
                t,
            ),
            Self::flag(
                "mark-drag",
                t!("Drag labels and tags"),
                Some(t!(
                    "Files dropped on a label or a tag in the sidebar get it, and so does a file or a folder that one is dragged onto. With a selected item, all that is selected gets it"
                )),
                s.marks.drag,
                |s, v| s.marks.drag = v,
                t,
            ),
        ];
        widgets::section("label-signs", t!("Labels and tags"), None, rows, t)
    }

    /// What is over the drives.
    pub(super) fn this_pc(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![Self::flag(
            "this-pc-folders",
            t!("Folders in This PC"),
            Some(t!("Home, Desktop, Documents and the others, over the drives")),
            s.this_pc.folders,
            |s, v| s.this_pc.folders = v,
            t,
        )];
        widgets::section("this-pc", t!("This PC"), None, rows, t)
    }

    /// The gallery's folders besides Pictures and Videos.
    pub(super) fn gallery(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        widgets::section("gallery", t!("Gallery"), None, Self::gallery_folders(s, t, cx), t)
    }

    /// The gallery's folders besides Pictures and Videos: added with a folder picker, each taken out with its
    /// cross.
    fn gallery_folders(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = vec![setting_row(
            t!("Gallery folders"),
            Some(t!(
                "Besides Pictures and Videos: their photos and videos show in the Gallery, with everything below them"
            )),
            vec![widgets::button("gallery-add", t!("Add a folder"), Some(IconName::Plus))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.browse(
                        &t!("A folder for the gallery"),
                        String::new(),
                        window,
                        cx,
                        |s, picked| {
                            // The picker names the folder as text.
                            let picked = PathBuf::from(picked);
                            if !s.gallery_folders.iter().any(|f| same_item(f, &picked)) {
                                s.gallery_folders.push(picked);
                            }
                        },
                    );
                }))
                .into_any_element()],
            t,
        )
        .into_any_element()];
        let across = theme::rem_size(cx) * 1.125;
        for (i, path) in s.gallery_folders.iter().enumerate() {
            let removed = path.clone();
            #[expect(clippy::disallowed_methods, reason = "the row names the folder on screen")]
            let folder = path.to_string_lossy().into_owned();
            rows.push(
                row_start()
                    .id(widgets::id(&["settings-gallery", &i.to_string()]))
                    .role(Role::ListItem)
                    .aria_label(SharedString::from(folder.clone()))
                    .test_support()
                    .gap(space(2.))
                    .px(space(4.))
                    .py(space(1.5))
                    .text_size(theme::size::SM)
                    .child(Glyph::Folder.picture(Some(&Location::from_path(path)), across, false, cx))
                    .child(widgets::path_line(folder.clone().into()))
                    .child(
                        Button::new(widgets::id(&["settings-gallery-remove", &i.to_string()]))
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .tooltip(t!("Take it out of the gallery"))
                            .accessibility_label(t!("Take {folder} out of the gallery", folder = folder))
                            .on_click(move |_, _, cx| {
                                let removed = removed.clone();
                                state::update(cx, |s| {
                                    s.gallery_folders.retain(|f| f.as_os_str() != removed.as_os_str());
                                });
                            }),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// Asks for a folder and hands it to `apply` (which changes the settings) when one is picked (`browse`).
    pub(crate) fn browse(
        &mut self,
        title: &str,
        start: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        apply: fn(&mut Settings, String),
    ) {
        let owner = core_bridge::hwnd_of(window);
        let picked = self
            .backend
            .pick_folder(title.to_owned(), Some(start).filter(|s| !s.is_empty()), owner);
        cx.spawn_in(window, async move |_, cx| {
            if let Some(folder) = pickers::chosen(picked, cx).await {
                cx.update(|_, cx| state::update(cx, |settings| apply(settings, folder)))
                    .ok();
            }
        })
        .detach();
    }

    /// The preview pane, and what it shows files with.
    pub(super) fn preview(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = vec![
            Self::flag(
                "preview-pane",
                t!("Preview pane"),
                keys_of(&actions::TogglePreview),
                s.preview.show_preview_pane,
                |s, v| s.preview.show_preview_pane = v,
                t,
            ),
            Self::choice(
                named(
                    "preview-place",
                    t!("Where the preview pane is"),
                    Some(where_the_preview_is(s)),
                ),
                &s.preview_place,
                vec![
                    (PreviewPlace::Files, t!("Beside the files")),
                    (PreviewPlace::Sidebar, t!("In the sidebar")),
                ],
                |s, v| s.preview_place = v,
                t,
                cx,
            ),
            Self::flag(
                "windows-previewers",
                t!("Use Windows' previewers"),
                Some(t!(
                    "For the files Glint doesn't show itself, such as older Office documents and fonts, as File Explorer's preview pane does"
                )),
                s.preview.windows_previewers,
                |s, v| s.preview.windows_previewers = v,
                t,
            ),
            Self::flag(
                "preview-edits-text",
                t!("Edit text files in the preview"),
                Some(t!(
                    "An Edit button over the text, in the preview pane and in Quick Look. Ctrl+S saves"
                )),
                s.texts.edited,
                |s, v| s.texts.edited = v,
                t,
            ),
            Self::flag(
                "video-covers",
                t!("Show covers for videos"),
                Some(t!(
                    "The cover in the file, or a picture from the video, as in File Explorer. Press it to play the video"
                )),
                s.videos.covers,
                |s, v| s.videos.covers = v,
                t,
            ),
        ];
        widgets::section("preview", t!("Preview"), None, rows, t)
    }

    /// Quick Look, over the files.
    pub(super) fn quick_look(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![
            Self::flag(
                "quick-look-plays",
                t!("Play music and videos with Space"),
                Some(t!(
                    "Quick Look starts them as it opens. The preview pane waits for Play."
                )),
                s.quick_look.plays,
                |s, v| s.quick_look.plays = v,
                t,
            ),
            Self::flag(
                "quick-look-window",
                t!("Open Quick Look in its own window"),
                Some(t!(
                    "It can go past Glint's edges and onto another monitor, and opens where you left it"
                )),
                s.quick_look.own_window,
                |s, v| s.quick_look.own_window = v,
                t,
            ),
        ];
        widgets::section("quick-look", t!("Quick Look"), None, rows, t)
    }

    /// Whose window Properties open.
    pub(super) fn properties(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![Self::flag(
            "own-properties",
            t!("Show Properties in Glint's own window"),
            Some(t!(
                "It opens at once, says what fills a folder and who may change a file, and has a button for Windows' own window. Shortcuts, drives and files on a phone always open that one. Off, everything does"
            )),
            s.properties.own_window,
            |s, v| s.properties.own_window = v,
            t,
        )];
        widgets::section("properties", t!("Properties"), None, rows, t)
    }

    /// Who copies and moves, and how.
    pub(super) fn copying(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![
            Self::flag(
                "fast-transfers",
                t!("Copy and move faster"),
                Some(t!(
                    "Glint copies small files and folders between this PC's SSDs itself, several at a time, and moves files to another place on their drive at once. Big copies, folders to move, and what needs a question are left to Windows. Off, Windows does all of it"
                )),
                s.transfers.fast,
                |s, v| s.transfers.fast = v,
                t,
            ),
            Self::flag(
                "own-progress",
                t!("Show progress in Glint's own window"),
                Some(t!(
                    "A copy, move or delete that takes a while says how far it is, with Pause and Cancel. Off, Windows' own window does. It also does when a name is taken, as Windows then asks what to keep"
                )),
                s.transfers.own_progress,
                |s, v| s.transfers.own_progress = v,
                t,
            ),
            Self::flag(
                "copy-queue",
                t!("Copy and move with Glint's queue"),
                Some(t!(
                    "Paste, drops and the other pane's copies wait their turn in the copy queue, with Pause and Resume, instead of Windows' copy dialog. It copies small files several at a time, so folders of thousands of them go much faster. Paste with the copy queue is in the folder's menu either way"
                )),
                s.file_ops.copy_queue,
                |s, v| s.file_ops.copy_queue = v,
                t,
            ),
            Self::flag(
                "verify-copies",
                t!("Check each copy the queue makes"),
                Some(t!(
                    "Each copy is read back from the disk and compared with its original (BLAKE3): it takes longer, and catches a disk or a cable that changes what it's given"
                )),
                s.file_ops.verify_copies,
                |s, v| s.file_ops.verify_copies = v,
                t,
            ),
        ];
        widgets::section("copying", t!("Copying and moving"), None, rows, t)
    }

    /// What deleting asks first.
    pub(super) fn deleting(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![
            Self::flag(
                "confirm-delete",
                t!("Ask before moving to the Recycle Bin"),
                None,
                s.file_ops.confirm_delete,
                |s, v| s.file_ops.confirm_delete = v,
                t,
            ),
            Self::flag(
                "confirm-delete-for-good",
                t!("Ask before deleting for good"),
                Some(keyed(
                    "Without it, {0} deletes at once, and nothing brings it back. Glint still asks in the Recycle Bin, and about what is too big for it",
                    &[&actions::DeletePermanently],
                )),
                s.for_good.confirm,
                |s, v| s.for_good.confirm = v,
                t,
            ),
        ];
        widgets::section("deleting", t!("Deleting"), None, rows, t)
    }

    /// What opens an archive, where a new one is made, and what becomes of what it is made of.
    pub(super) fn archives(s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        let rows = vec![
            Self::choice(
                named(
                    "archives-open",
                    t!("Double-clicking an archive"),
                    Some(t!(
                        "Enter does the same. The other way is on its right-click menu, and both can have keys of their own in Keyboard shortcuts"
                    )),
                ),
                &s.archives.in_their_app,
                vec![
                    // For translators: what a double-click on an archive does.
                    (false, t!("Opens it like a folder")),
                    (true, t!("Opens it with its app")),
                ],
                |s, v| s.archives.in_their_app = v,
                t,
                cx,
            ),
            Self::flag(
                "archives-delete-originals",
                t!("Delete the originals after archiving"),
                Some(t!(
                    "Items that are compressed or dropped on an archive go to the Recycle Bin once the archive is checked to hold all of them. Undo brings them back"
                )),
                s.archives.deletes_originals,
                |s, v| s.archives.deletes_originals = v,
                t,
            ),
            Self::flag(
                "archives-in-other-pane",
                t!("Save new archives in the other pane"),
                // For translators: "Compress to" is a menu's name.
                Some(t!(
                    "With two panes, Compress to makes the archive in the folder of the other pane instead of beside the items"
                )),
                s.archives.in_other_pane,
                |s, v| s.archives.in_other_pane = v,
                t,
            ),
        ];
        // For translators: the title of the settings about zip and 7z files.
        widgets::section("archives", t!("Archives"), None, rows, t)
    }

    /// Glint on File Explorer's menu, and in its place.
    pub(super) fn file_explorer(&self, t: &theme::Tokens) -> AnyElement {
        let rows = vec![self.integration.clone().into_any_element()];
        widgets::section("file-explorer", t!("File Explorer"), None, rows, t)
    }
}

/// The row under a choice that has "Another folder" among its answers: which folder that is, and the way to pick it.
struct PickedFolder {
    /// The id of its button.
    id: &'static str,
    name: SharedString,
    /// What it says until a folder is picked.
    none: SharedString,
    /// The title of the window that picks one.
    title: SharedString,
    /// Keeps the one that was picked. The window names it as text.
    pick: fn(&mut Settings, String),
}

impl PickedFolder {
    /// The row while `folder` is the one.
    fn over(self, folder: &Path, t: &theme::Tokens, cx: &mut Context<SettingsView>) -> AnyElement {
        #[expect(clippy::disallowed_methods, reason = "the row names the folder on screen")]
        let shown = folder.to_string_lossy().into_owned();
        let start = shown.clone();
        let hint = if shown.is_empty() { self.none } else { shown.into() };
        let (title, pick) = (self.title, self.pick);
        let button = widgets::button(self.id, t!("Choose a folder…"), Some(IconName::FolderOpen))
            .on_click(cx.listener(move |this, _, window, cx| this.browse(&title, start.clone(), window, cx, pick)));
        setting_row(self.name, Some(hint), vec![button.into_any_element()], t)
    }
}

/// What is under the choice of the preview pane's place. A sidebar that opens on hover has no room for the pane, so the choice
/// waits for one that stays open.
pub(super) fn where_the_preview_is(s: &Settings) -> SharedString {
    if s.rail.opens_on_hover {
        t!("Beside the files for as long as the sidebar expands on hover")
    } else {
        t!("In the sidebar it keeps its place under the folders, and the files have the whole width")
    }
}
