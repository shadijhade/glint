//! The commands Ctrl+K lists for what the window shows, group by group: find and view, tabs, panes, files, edits,
//! the basket and the app.

use super::files::{
    custom_commands, goes_elsewhere, inspect_and_clean, keywords, marks, marks_files, share_and_files,
    to_the_other_pane, tools,
};
use super::{Change, Closed, Command, Inputs, Kind, Listing, Preview, Run, SEND_TO_FOLDER, Sidebar, WorkspaceDo};
use crate::actions;
use crate::components::keyed::keys_of;
use crate::components::menus::kinds::{can_rotate, kept_by, on_a_drive};
use crate::components::menus::{MenuEvent, reselect_label};
use crate::components::plugin_pages::ways;
use crate::components::style::is_studio_in;
use crate::explorer::{QuarterTurn, is_disk_image};
use crate::kit::prelude::*;
use crate::{i18n, notices, t};
use glint_model::aware::Algo;
use glint_model::columns::media_sort_label;
use glint_model::entries::{FoldersAt, SortKey, is_closed};
use glint_model::format::format_date_shared;
use glint_model::grid::{TILE_SIZES, TileSize};
use glint_model::groups::{GROUP_BYS, GroupBy};
use glint_model::location::{self, Location};
use glint_model::num::nearest_f64;
use glint_model::paths::into_text;
use glint_model::store::{PreviewPlace, Theme};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Shape {
    /// Only as a list: there is no grid to switch to.
    ListOnly,
    /// As a list now, and it could be a grid or columns.
    List,
    /// As the grid.
    Grid,
    /// As photos, each in its own shape.
    Photos,
    /// In columns.
    Columns,
    /// The disk usage map or Time Machine stands in the files' place: each view leads back to them.
    Covered,
}

/// Get access, Find, the Recycle Bin's selection, folder sizes, the views, disk usage and Time Machine.
pub(super) fn find_and_view(inputs: &Inputs, place: &Place, shape: Shape, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    let bin = place.bin;
    // What is measured or gone through is a folder on a disk, not a server's list of shares, nor a phone's.
    let on_disk = place.in_folder && !inputs.listing.finding && !place.shares.listed && !inputs.path.is_on_device();
    if let Some(tab) = inputs.tab {
        push(
            inputs.closed.can_get_access,
            Command::change(
                "get-access",
                t!("Get access to this folder"),
                I::ShieldCheck,
                Change::GetAccess(tab),
            ),
        );
    }
    push(
        true,
        Command::action(
            "find",
            if bin {
                t!("Filter what's in the Recycle Bin")
            } else {
                t!("Find files in this folder")
            },
            I::Search,
            || Box::new(actions::SearchHere),
        ),
    );
    push(
        bin && inputs.selection.chosen,
        menu(
            "restore",
            t!("Restore the selection where it was deleted from"),
            I::RotateCcw,
            MenuEvent::Restore {
                paths: inputs.selected.as_slice().into(),
            },
        ),
    );
    push(
        bin && inputs.selection.chosen,
        Command::action("purge", t!("Delete the selection for good"), I::Trash, || {
            Box::new(actions::DeletePermanently)
        }),
    );
    push(
        on_disk && !inputs.closed.unlisted,
        menu(
            "sizes",
            t!("Calculate folder sizes"),
            I::HardDrive,
            MenuEvent::FolderSizes,
        ),
    );
    view_rows(shape, push);
    push(
        // The columns of a search and of the Recycle Bin are always the same.
        shape == Shape::List && !inputs.listing.finding && !bin,
        Command::action(
            "choose-columns",
            t!("Choose the list's columns…"),
            I::Columns3Cog,
            || Box::new(actions::ChooseColumns),
        ),
    );
    sort_rows(inputs, shape, push);
    push(
        on_disk && !inputs.listing.in_archive,
        Command::action(
            "disk-usage",
            if inputs.view.mapped {
                t!("Back to the file list")
            } else {
                t!("Disk usage")
            },
            I::LayoutDashboard,
            || Box::new(actions::DiskUsage),
        ),
    );
    push(
        on_disk && !inputs.listing.in_archive,
        Command::action("time-machine", t!("Time Machine scrubber"), I::RotateCcwClock, || {
            Box::new(actions::ToggleTimeMachine)
        }),
    );
}

/// The list, the grid and the photos, where a tab lists something: the ones that it isn't shown as.
fn view_rows(shape: Shape, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        !matches!(shape, Shape::ListOnly | Shape::List),
        Command::action("view-list", t!("Show as a list"), I::List, || {
            Box::new(actions::ListView)
        }),
    );
    push(
        !matches!(shape, Shape::ListOnly | Shape::Grid),
        Command::action(
            "view-grid",
            t!("Show as a grid, with thumbnails"),
            I::LayoutGrid,
            || Box::new(actions::GridView),
        ),
    );
    push(
        !matches!(shape, Shape::ListOnly | Shape::Photos),
        Command::action(
            "view-photos",
            t!("Show as photos, each picture and video in its own shape"),
            I::LayoutTemplate,
            || Box::new(actions::PhotosView),
        ),
    );
}

/// The columns view, the sort keys, the order and the place of the folders, where a tab lists something.
fn sort_rows(inputs: &Inputs, shape: Shape, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        !matches!(shape, Shape::ListOnly | Shape::Columns),
        Command::action("view-columns", t!("Show in columns"), I::Columns3, || {
            Box::new(actions::ColumnsView)
        }),
    );
    for (id, label, key) in [
        ("sort-name", t!("Name"), SortKey::Name),
        ("sort-modified", t!("Date modified"), SortKey::Modified),
        ("sort-type", t!("Type"), SortKey::Type),
        ("sort-size", t!("Size"), SortKey::Size),
        ("sort-ondisk", t!("Size on disk"), SortKey::OnDisk),
        ("sort-taken", t!("Date taken"), SortKey::Taken),
    ] {
        push(
            shape != Shape::ListOnly && (key != SortKey::OnDisk || inputs.view.size_sorts.contains(&key)),
            Command::change(
                id,
                t!("Sort by {name}", name = label),
                I::ArrowUpDown,
                Change::Sort(key),
            ),
        );
    }
    for &key in inputs.view.media_sorts {
        let Some(name) = media_sort_label(key) else { continue };
        push(
            shape != Shape::ListOnly,
            Command::change(
                format!("sort-{}", name.to_lowercase()),
                t!("Sort by {name}", name = i18n::translate(name)),
                I::ArrowUpDown,
                Change::Sort(key),
            ),
        );
    }
    for (id, label, desc, icon) in [
        ("sort-ascending", t!("Sort ascending"), false, I::ArrowUp),
        ("sort-descending", t!("Sort descending"), true, I::ArrowDown),
    ] {
        push(
            shape != Shape::ListOnly,
            Command::change(id, label, icon, Change::SortOrder(desc)),
        );
    }
    let Some(now) = inputs.view.folders_at else { return };
    for (id, label, at) in [
        ("folders-first", t!("Sort folders first"), FoldersAt::First),
        ("files-first", t!("Sort files first"), FoldersAt::Last),
        ("folders-among", t!("Sort folders and files together"), FoldersAt::Among),
    ] {
        let mut command = Command::change(id, label, I::ArrowUpDown, Change::FoldersAt(at));
        command.search_only = true;
        push(shape != Shape::ListOnly && at != now, command);
    }
}

/// Zoom, and each tile size (found once something is typed).
pub(super) fn tile_commands(inputs: &Inputs, can_grid: bool, grid: bool, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    let tile = inputs.tiles.size;
    push(
        grid && inputs.tiles.bigger != tile,
        Command::action("zoom-in", t!("Zoom in: larger tiles"), I::ZoomIn, || {
            Box::new(actions::GridLarger)
        }),
    );
    push(
        grid && inputs.tiles.smaller != tile,
        Command::action("zoom-out", t!("Zoom out: smaller tiles"), I::ZoomOut, || {
            Box::new(actions::GridSmaller)
        }),
    );
    // Each size, once something's typed ("large", "tiles"): the grid at that size.
    for spec in TILE_SIZES {
        if can_grid && !(grid && spec.size == tile) {
            let mut command = Command::change(
                format!("tiles-{}", spec.size.as_str()),
                t!("{label} tiles", label = i18n::translate(spec.label)),
                I::LayoutGrid,
                Change::Tiles(spec.size),
            );
            command.search_only = true;
            if grid && spec.size == TileSize::Medium {
                command.shortcut = keys_of(&actions::GridReset);
            }
            push(true, command);
        }
    }
}

/// Quick Look, hidden items, the frozen order, the flat view, the preview pane and moving around.
pub(super) fn toggles_and_navigation(inputs: &Inputs, in_folder: bool, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        inputs.selection.focused,
        Command::action("quick-look", t!("Quick Look"), I::Eye, || Box::new(actions::QuickLook)),
    );
    push(
        true,
        Command::action(
            "hidden",
            if inputs.look.show_hidden {
                t!("Hide hidden items")
            } else {
                t!("Show hidden items")
            },
            if inputs.look.show_hidden { I::EyeOff } else { I::Eye },
            || Box::new(actions::ToggleHidden),
        ),
    );
    push(
        inputs.tab.is_some() && !inputs.listing.finding && !inputs.listing.in_archive && !inputs.path.is_page(),
        Command::action(
            "freeze-order",
            t!("Freeze order: keep this folder's list where it is while files change, or sort it again"),
            I::Lock,
            || Box::new(actions::FreezeOrder),
        ),
    );
    push(
        inputs.listing.flat || inputs.view.can_flat,
        Command::action(
            "flat-view",
            if inputs.listing.flat {
                t!("Leave the flat view, back to the folder")
            } else {
                t!("Flat view: every file in this folder and its subfolders as one list")
            },
            I::Layers,
            || Box::new(actions::FlatView),
        ),
    );
    push(
        true,
        Command::action(
            "preview",
            if inputs.look.preview == Preview::Hidden {
                t!("Show preview pane")
            } else {
                t!("Hide preview pane")
            },
            I::PanelRight,
            || Box::new(actions::TogglePreview),
        ),
    );
    let (words, glyph) = match inputs.look.preview {
        Preview::At(PreviewPlace::Sidebar) => (t!("Move the preview beside the files"), I::PanelRight),
        _ => (t!("Move the preview to the sidebar"), I::PanelLeft),
    };
    push(
        matches!(inputs.look.preview, Preview::At(_)),
        Command::action("move-preview", words, glyph, || Box::new(actions::MovePreview)),
    );
    push(
        true,
        Command::action("refresh", t!("Refresh"), I::RotateCw, || Box::new(actions::Refresh)),
    );
    push(
        inputs.history.can_back,
        Command::action("back", t!("Back"), back_icon(), || Box::new(actions::Back)),
    );
    push(
        inputs.history.can_forward,
        Command::action("forward", t!("Forward"), forward_icon(), || Box::new(actions::Forward)),
    );
    push(
        in_folder,
        Command::action("up", t!("Up one folder"), I::ArrowUp, || Box::new(actions::Up)),
    );
    push(
        true,
        Command::action("hop", t!("Hop mode"), I::Keyboard, || Box::new(actions::HopMode)),
    );
}

/// The places to go to, then a new tab and a new window.
pub(super) fn places_and_windows(inputs: &Inputs, bin: bool, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    use location::Place as Spot;
    if let Some(path) = &inputs.copied_path {
        // Not the action: that reads the clipboard again, and this opens the path it shows.
        let run = Run::GoTo(path.clone());
        let mut command = Command::new(
            "go-to-copied",
            t!("Go to copied path"),
            I::FolderInput,
            Kind::Action,
            run,
        );
        command.detail = Some(path.clone().into());
        command.shortcut = keys_of(&actions::GoToCopied);
        push(true, command);
    }
    push(
        true,
        Command::go("this-pc", t!("This PC"), I::Monitor, Location::Place(Spot::ThisPc)),
    );
    push(
        !inputs.path.is_recent(),
        Command::go(
            "recent",
            t!("Recent: the files opened lately"),
            I::Clock,
            Location::Place(Spot::Recent),
        ),
    );
    push(
        !inputs.path.is_gallery(),
        Command::go(
            "gallery",
            t!("Gallery: your photos and videos, by month"),
            I::Images,
            Location::Place(Spot::Gallery),
        ),
    );
    push(
        !bin,
        Command::go(
            "recycle-bin",
            t!("Recycle Bin"),
            I::Trash,
            Location::Place(Spot::RecycleBin),
        ),
    );
    for way in ways(&inputs.plugins) {
        let mut command = Command::go(way.place.text(), way.name.clone(), way.icon, way.to());
        command.detail = Some(way.about.clone());
        push(inputs.path != way.to(), command);
    }
    push(
        true,
        Command::new(
            "empty-bin",
            t!("Empty the Recycle Bin"),
            I::Trash,
            Kind::Action,
            Run::Menu(MenuEvent::EmptyRecycleBin),
        ),
    );
    push(
        true,
        Command::action("new-tab", t!("New tab"), I::Plus, || Box::new(actions::NewTab)),
    );
    push(true, {
        let mut command = menu(
            "new-window",
            t!("New window"),
            I::AppWindow,
            MenuEvent::OpenInNewWindow {
                folder: inputs.path.clone(),
            },
        );
        command.shortcut = keys_of(&actions::NewWindow);
        command
    });
}

/// Closing, moving and switching tabs.
pub(super) fn tab_commands(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        inputs.tabs > 1 || inputs.panes.split,
        Command::action("close-tab", t!("Close tab"), I::X, || Box::new(actions::CloseTab)),
    );
    if let Some(tab) = inputs.tab {
        push(
            inputs.tabs > 1,
            Command::change(
                "close-other-tabs",
                t!("Close the other tabs"),
                I::X,
                Change::CloseOthers(tab),
            ),
        );
        push(
            true,
            Command::change("duplicate-tab", t!("Duplicate tab"), I::Copy, Change::Duplicate(tab)),
        );
    }
    if let Some(tab) = inputs.tab {
        push(
            inputs.panes.dual && inputs.tabs > 1,
            Command::change(
                "move-tab",
                t!("Move the tab to the other pane"),
                I::ArrowRightLeft,
                Change::MoveTab(tab),
            ),
        );
    }
    push(
        inputs.history.can_reopen,
        Command::action("reopen-tab", t!("Reopen closed tab"), I::RotateCcw, || {
            Box::new(actions::ReopenClosedTab)
        }),
    );
    push(
        inputs.tabs > 1,
        Command::action("next-tab", t!("Next tab"), I::ChevronRight, || {
            Box::new(actions::NextTab)
        }),
    );
    push(
        inputs.tabs > 1,
        Command::action("previous-tab", t!("Previous tab"), I::ChevronLeft, || {
            Box::new(actions::PreviousTab)
        }),
    );
}

/// The panes: opening a second one, grouping, comparing, switching, swapping, laying out and sizing.
pub(super) fn pane_commands(inputs: &Inputs, in_folder: bool, place: &Place, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        true,
        Command::action(
            "dual",
            if inputs.panes.dual {
                t!("Close the second pane")
            } else {
                t!("Dual pane: two folders side by side")
            },
            I::Columns2,
            || Box::new(actions::DualPane),
        ),
    );
    for spec in GROUP_BYS {
        let label = if spec.by == GroupBy::None {
            t!("Group by: nothing (no headers in the list)")
        } else {
            t!(
                "Group by {label}: headers in the list",
                label = i18n::translate(spec.label)
            )
        };
        push(
            lists_files(inputs),
            Command::change(
                format!("group-{}", format!("{:?}", spec.by).to_lowercase()),
                label,
                I::ListTree,
                Change::Group(spec.by),
            ),
        );
    }
    push(
        true,
        Command::action(
            "compare-panes",
            t!("Compare panes: highlight differences between both panes"),
            I::GitCompareArrows,
            || Box::new(actions::ComparePanes),
        ),
    );
    push(
        inputs.panes.split,
        Command::action("switch-pane", t!("Switch to the other pane"), I::ArrowRightLeft, || {
            Box::new(actions::OtherPane)
        }),
    );
    push(
        inputs.panes.split,
        Command::action("swap-panes", t!("Swap panes"), I::ArrowLeftRight, || {
            Box::new(actions::SwapPanes)
        }),
    );
    push(
        in_folder && !inputs.listing.finding,
        Command::action(
            "open-other",
            if inputs.panes.split {
                t!("Show this folder in the other pane")
            } else {
                t!("Show this folder side by side")
            },
            I::Columns2,
            || Box::new(actions::ShowInOtherPane),
        ),
    );
    // A folder to go to, which Ctrl+Enter opens in a tab of its own.
    let mut open_here = Command::go(
        "open-here",
        t!("Open the other pane's folder here"),
        I::FolderInput,
        place.other.clone().unwrap_or_default(),
    );
    open_here.shortcut = keys_of(&actions::OtherPaneHere);
    push(place.other.is_some(), open_here);
    layout_commands(inputs, push);
}

/// How several panes are laid out, and keeping the group they are.
fn layout_commands(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        inputs.panes.split && inputs.panes.uneven,
        Command::change("even-panes", t!("Even out the panes"), I::Columns2, Change::EvenPanes),
    );
    push(
        inputs.panes.split,
        Command::action(
            "arrange-panes",
            t!("Arrange the panes another way"),
            I::LayoutGrid,
            || Box::new(actions::ArrangePanes),
        ),
    );
    push(
        inputs.panes.split,
        Command::action("zoom-pane", t!("Zoom this pane, or put it back"), I::Maximize2, || {
            Box::new(actions::ZoomPane)
        }),
    );
    if let Some(group) = inputs.panes.group {
        push(
            true,
            Command::change("pin-group", t!("Pin group"), I::Pin, Change::PinGroup(group)),
        );
    }
}

/// What is done to the files: share, extract, copy to the other pane, marks, tools.
pub(super) fn file_commands(
    inputs: &Inputs,
    in_folder: bool,
    place: &Place,
    labels: &[String],
    push: &mut impl FnMut(bool, Command),
) {
    use IconName as I;
    for command in share_and_files(inputs, place) {
        push(true, command);
    }
    if let Some(top) = &inputs.archive_top {
        push(
            true,
            menu(
                "extract-all",
                if top.single_file {
                    t!("Extract the file next to the archive")
                } else {
                    t!("Extract all: everything into a folder next to the archive")
                },
                I::ArchiveRestore,
                MenuEvent::ExtractHere {
                    path: top.outer.clone(),
                },
            ),
        );
    }
    for command in to_the_other_pane(inputs, place) {
        push(true, command);
    }
    push(
        goes_elsewhere(inputs, place).is_some(),
        Command::action(SEND_TO_FOLDER, t!("Move or copy to a folder"), I::FolderOutput, || {
            Box::new(actions::SendToFolder)
        }),
    );
    item_commands(inputs, place, push);
    for command in marks(inputs, place, labels) {
        push(true, command);
    }
    for command in marks_files(inputs, place) {
        push(true, command);
    }
    push(
        inputs.selection.chosen && !place.bin || in_folder && !inputs.listing.finding,
        Command::action(
            "copy-path",
            // The action copies the selection's paths, and the folder's only while nothing is selected.
            match inputs.selected.len() {
                0 => t!("Copy this folder's path"),
                1 => t!("Copy path"),
                _ => t!("Copy paths"),
            },
            I::ClipboardCopy,
            || Box::new(actions::CopyPath),
        ),
    );
    for command in tools(inputs, place) {
        push(true, command);
    }
    for command in custom_commands(inputs, place) {
        push(true, command);
    }
    for command in keywords(&inputs.plugins) {
        push(true, command);
    }
}

/// The item menu's rows for the selection: the pictures Glint can turn, one disk image, one checksum file, and
/// previous versions of one item on a drive.
fn item_commands(inputs: &Inputs, place: &Place, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    // What is in the Recycle Bin is restored or deleted, and its menu offers none of these either.
    if place.bin {
        return;
    }
    let turnable: Arc<[PathBuf]> = inputs
        .chosen_entries
        .iter()
        .filter(|e| can_rotate(e))
        .map(|e| e.path.clone())
        .collect();
    for (id, label, icon, turn) in [
        (
            "rotate-right",
            t!("Rotate right"),
            I::RotateCwSquare,
            QuarterTurn::Clockwise,
        ),
        (
            "rotate-left",
            t!("Rotate left"),
            I::RotateCcwSquare,
            QuarterTurn::Counterclockwise,
        ),
    ] {
        push(
            !turnable.is_empty(),
            menu(
                id,
                label,
                icon,
                MenuEvent::Rotate {
                    paths: turnable.clone(),
                    turn,
                },
            ),
        );
    }
    if let [one] = inputs.chosen_entries.as_slice() {
        push(
            is_disk_image(one) && inputs.is_on_disk() && !place.closed_items,
            menu(
                "mount",
                t!("Mount"),
                I::Disc3,
                MenuEvent::Mount { path: one.path.clone() },
            ),
        );
        push(
            !one.dir && inputs.is_on_disk() && !place.closed_items && Algo::of_sums_file(&one.name).is_some(),
            menu(
                "check-sums",
                t!("Check files in this folder"),
                I::FileCheck,
                MenuEvent::CheckSums {
                    path: into_text(one.path.clone()),
                },
            ),
        );
        push(
            !place.closed_items && !inputs.listing.in_archive && on_a_drive(&one.path),
            menu(
                "previous-versions",
                t!("Previous versions…"),
                I::ArchiveRestore,
                MenuEvent::PreviousVersions {
                    path: into_text(one.path.clone()),
                },
            ),
        );
    }
}

/// What selects items.
fn select_commands(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    let lists = lists_files(inputs);
    push(
        lists,
        Command::change(
            "invert-selection",
            t!("Invert selection"),
            I::ListChecks,
            Change::InvertSelection,
        ),
    );
    push(
        lists,
        Command::action("select-all", t!("Select all"), I::ListChecks, || {
            Box::new(actions::SelectAll)
        }),
    );
    push(
        inputs.selection.groups,
        Command::change(
            "select-group",
            t!("Select the whole group"),
            I::ListChecks,
            Change::SelectGroup,
        ),
    );
    push(
        inputs.selection.groups,
        Command::action("fold-group", t!("Collapse or expand this group"), I::ListTree, || {
            Box::new(actions::FoldGroup)
        }),
    );
    push(
        inputs.selection.groups,
        Command::action("fold-all-groups", t!("Collapse all groups"), I::ChevronsDownUp, || {
            Box::new(actions::FoldAllGroups)
        }),
    );
    push(
        inputs.selection.groups,
        Command::action("unfold-all-groups", t!("Expand all groups"), I::ChevronsUpDown, || {
            Box::new(actions::UnfoldAllGroups)
        }),
    );
    push(
        lists,
        Command::action("select-newest", t!("Go to the newest item"), I::Clock, || {
            Box::new(actions::SelectNewest)
        }),
    );
    if let Some(count) = inputs.selection.can_reselect {
        push(
            true,
            Command::action("reselect", reselect_label(count), I::ListChecks, || {
                Box::new(actions::Reselect)
            }),
        );
    }
}

/// The item menu's Rename, Cut, Copy and Delete, and the batch rename.
fn selection_commands(inputs: &Inputs, place: &Place, makes: bool, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    let several = inputs.selected.len() > 1;
    let files = inputs.selection.chosen && !place.bin;
    let change = files && !inputs.listing.in_archive && !place.closed_items && !place.shares.chosen;
    push(
        change && !several,
        Command::action("rename", t!("Rename"), I::PenLine, || Box::new(actions::Rename)),
    );
    push(
        // Several items are renamed wherever they are listed, and a folder's own items in the folder. On a phone each is
        // by itself.
        (makes || change && several) && !inputs.path.is_on_device(),
        Command::action(
            "batch-rename",
            // What `Explorer::batch_rename` opens with: the selection when it is several items, else the folder's.
            if several {
                t!("Rename the selected items")
            } else {
                t!("Rename items in this folder")
            },
            I::PenLine,
            || Box::new(actions::BatchRename),
        ),
    );
    push(
        change,
        Command::action("cut", t!("Cut"), I::Scissors, || Box::new(actions::Cut)),
    );
    push(
        files,
        Command::action("copy", t!("Copy"), I::Copy, || Box::new(actions::Copy)),
    );
    push(
        change,
        Command::action("delete", t!("Delete"), I::Trash, || Box::new(actions::Delete)),
    );
}

/// Pin, select, rename, copy, delete, and what New makes.
pub(super) fn edit_commands(inputs: &Inputs, place: &Place, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    // Things can be made in the folder shown.
    let makes = place.writable() && !inputs.listing.finding && !place.shut();
    // Windows' templates and the copy queue write to a disk.
    let writes = makes && !inputs.path.is_on_device();
    let mut pins = inputs.pinned.iter().chain(&inputs.pinned_files);
    let pinned = pins.any(|pin| *pin == inputs.path);
    push(
        place.in_folder,
        Command::change(
            "pin",
            if pinned {
                t!("Unpin this folder")
            } else {
                t!("Pin this folder to the sidebar")
            },
            if pinned { I::PinOff } else { I::Pin },
            Change::TogglePin(inputs.path.clone()),
        ),
    );
    select_commands(inputs, push);
    selection_commands(inputs, place, makes, push);
    push(
        makes,
        Command::action("new-folder", t!("New folder"), I::FolderPlus, || {
            Box::new(actions::NewFolder)
        }),
    );
    push(
        writes,
        menu(
            "new-file",
            t!("New text document"),
            I::FilePlus,
            MenuEvent::NewTextDocument,
        ),
    );
    for (ext, name) in &inputs.new_kinds {
        push(
            writes,
            menu(
                &format!("new-{ext}"),
                t!("New {kind}", kind = name),
                I::FilePlus,
                MenuEvent::NewOfKind { ext: ext.clone() },
            ),
        );
    }
    push(
        place.takes_files(),
        Command::action("paste", t!("Paste"), I::ClipboardPaste, || Box::new(actions::Paste)),
    );
    push(
        writes,
        Command::new(
            "paste-queued",
            t!("Paste with the copy queue: pause, resume, and each copy checked"),
            I::ClipboardPaste,
            Kind::Action,
            Run::Menu(MenuEvent::PasteQueued {
                folder: inputs.path.to_path_buf(),
            }),
        ),
    );
}

/// The basket's drawer, Add to basket, and the basket's own jobs while it holds something.
fn basket_rows(inputs: &Inputs, place: &Place, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        true,
        Command::action(
            "basket-drawer",
            t!("Basket: open or close its drawer"),
            I::Package,
            || Box::new(actions::ToggleBasket),
        ),
    );
    let mut add = Command::new(
        "add-to-basket",
        t!("Add to basket: gather the selection to move, copy, zip or rename together"),
        I::Package,
        Kind::Action,
        // The basket holds its items as text.
        Run::Menu(MenuEvent::BasketAdd {
            paths: inputs.selected.iter().map(into_text).collect(),
        }),
    );
    add.shortcut = keys_of(&actions::AddToBasket);
    push(inputs.selection.chosen && !inputs.listing.in_archive, add);
    // Its drawer calls these "Zip" or "Move here". Here they stand among the selection's own commands, so each says that
    // it is the basket's.
    let holds = inputs.basket > 0;
    let here = holds && place.takes_files();
    push(
        here,
        menu(
            "basket-move",
            t!("Basket: move everything in it here"),
            I::FolderInput,
            MenuEvent::BasketMove,
        ),
    );
    push(
        here,
        menu(
            "basket-copy",
            t!("Basket: copy everything in it here"),
            I::Copy,
            MenuEvent::BasketCopy,
        ),
    );
    push(
        holds,
        menu(
            "basket-zip",
            t!("Basket: compress everything in it to a zip file"),
            I::Package,
            MenuEvent::BasketZip,
        ),
    );
    push(
        holds,
        menu(
            "basket-rename",
            t!("Basket: rename everything in it together"),
            I::PenLine,
            MenuEvent::BasketRename,
        ),
    );
    push(
        holds,
        menu(
            "basket-empty",
            t!("Empty the basket: the files stay where they are"),
            I::Trash,
            MenuEvent::BasketEmpty,
        ),
    );
}

/// The basket, Paste as link, inspecting and cleaning, then Properties and the theme.
pub(super) fn basket_and_properties(
    inputs: &Inputs,
    writable: bool,
    place: &Place,
    push: &mut impl FnMut(bool, Command),
) {
    use IconName as I;
    basket_rows(inputs, place, push);
    push(
        writable
            && !inputs.listing.finding
            && !inputs.closed.shut
            && inputs.files_on_clipboard
            && !inputs.path.is_on_device(),
        Command::new(
            "paste-as-link",
            t!("Paste as link: a junction, hardlink or shortcut to what was copied"),
            I::Link,
            Kind::Action,
            Run::Menu(MenuEvent::PasteAsLink {
                folder: inputs.path.to_path_buf(),
            }),
        ),
    );
    for command in inspect_and_clean(inputs, place) {
        push(true, command);
    }
    if let Some(outer) = &inputs.archive_outer {
        push(
            true,
            Command::new(
                "archive-properties",
                t!("Archive properties"),
                I::Info,
                Kind::Action,
                Run::Properties(outer.clone()),
            ),
        );
    }
    push(
        // A server has none, nor a place such as Recent, but what they list does.
        writable || inputs.selection.chosen && !place.bin && !inputs.listing.in_archive,
        Command::action("properties", t!("Properties"), I::Info, || {
            Box::new(actions::Properties)
        }),
    );
    // From the theme showing, which System leaves to Windows.
    push(
        true,
        if inputs.look.dark {
            Command::change(
                "theme",
                t!("Switch to light theme"),
                I::Sun,
                Change::Theme(Theme::Light),
            )
        } else {
            Command::change("theme", t!("Switch to dark theme"), I::Moon, Change::Theme(Theme::Dark))
        },
    );
    wallpaper_rows(inputs, push);
}

/// Glint's wallpaper: choosing one, and for one that is chosen showing or hiding it and the next of several.
fn wallpaper_rows(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        true,
        Command::change(
            "wallpaper",
            t!("Choose a wallpaper for Glint"),
            I::Wallpaper,
            Change::ChooseWallpaper,
        ),
    );
    if let Some(on) = inputs.look.wallpaper {
        push(
            true,
            if on {
                Command::change(
                    "wallpaper-shown",
                    t!("Hide the wallpaper"),
                    I::EyeOff,
                    Change::Wallpaper(false),
                )
            } else {
                Command::change(
                    "wallpaper-shown",
                    t!("Show the wallpaper"),
                    I::Eye,
                    Change::Wallpaper(true),
                )
            },
        );
    }
    push(
        inputs.look.wallpapers,
        Command::change("wallpaper-next", t!("Next wallpaper"), I::Images, Change::NextWallpaper),
    );
}

/// Undo, Redo, Settings, shortcuts, remote connections and workspaces.
pub(super) fn app_commands(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    if let Some(what) = &inputs.undo {
        push(
            true,
            Command::action("undo", notices::undo::command(what), I::Undo2, || {
                Box::new(actions::Undo)
            }),
        );
    }
    for (nth, step) in inputs.undo_earlier.iter().enumerate() {
        let label = notices::undo::command(&step.what);
        let when = format_date_shared(step.at, inputs.now, i18n::language());
        let item = step.first.as_deref().filter(|&name| !label.contains(name));
        let run = Run::Undo(step.id);
        let mut undo = Command::new(format!("undo-{}", step.id.0), label, I::Undo2, Kind::Action, run);
        undo.detail = Some(i18n::join(&[item.unwrap_or_default(), &when], i18n::Separator::Dot).into());
        // They stay in this order, behind the one that Ctrl+Z takes back.
        undo.weight = -nearest_f64(nth + 1);
        undo.search_only = true;
        push(true, undo);
    }
    if let Some(what) = &inputs.redo {
        let mut redo = Command::action("redo", t!("Redo"), I::Redo2, || Box::new(actions::Redo));
        redo.detail = Some(notices::undo::done(what));
        push(true, redo);
    }
    push(
        true,
        Command::action("settings", t!("Settings"), I::Settings, || {
            Box::new(actions::OpenSettings)
        }),
    );
    push(
        true,
        Command::action("themes", t!("Themes"), I::Palette, || Box::new(actions::OpenThemes)),
    );
    // Once it is here, its page is among those of the plugins.
    push(
        !is_studio_in(&inputs.plugins),
        Command::action("theme-studio", t!("Theme Studio"), I::Paintbrush, || {
            Box::new(actions::OpenStudio)
        }),
    );
    let (words, picture) = match inputs.look.sidebar {
        // For translators: it is a strip of icons then, and as wide as before while the pointer is on it.
        Sidebar::Expanded => (t!("Collapse the sidebar"), I::PanelLeftClose),
        Sidebar::Collapsed => (t!("Expand the sidebar"), I::PanelLeftOpen),
    };
    push(
        true,
        Command::action("sidebar", words, picture, || Box::new(actions::ToggleSidebar)),
    );
    push(
        true,
        Command::action("edit-sidebar", t!("Edit sidebar"), I::SlidersHorizontal, || {
            Box::new(actions::EditSidebar)
        }),
    );
    push(
        true,
        Command::action("explorers-pins", t!("Add File Explorer's pins"), I::Pin, || {
            Box::new(actions::AddExplorersPins)
        }),
    );
    push(
        true,
        Command::action("shortcuts", t!("Keyboard shortcuts"), I::Keyboard, || {
            Box::new(actions::ShowShortcuts)
        }),
    );
    push(
        true,
        Command::action("plugins", t!("Plugin marketplace"), I::Blocks, || {
            Box::new(actions::OpenPlugins)
        }),
    );
    push(
        true,
        Command::action("make-plugin", t!("Make a plugin"), I::Hammer, || {
            Box::new(actions::MakePlugin)
        }),
    );
    push(
        true,
        Command::new(
            "add-remote",
            t!("Add a remote connection"),
            I::PlugZap,
            Kind::Action,
            Run::AddRemote,
        ),
    );
    workspace_commands(inputs, push);
}

/// The window as it is now, kept under a name, and those kept before.
fn workspace_commands(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        true,
        Command::new(
            "workspace-save",
            t!("Save workspace as…"),
            I::Layers,
            Kind::Action,
            Run::Workspace(WorkspaceDo::SaveAs),
        ),
    );
    for (id, name, current) in &inputs.workspaces {
        let mut switch = Command::new(
            format!("workspace-{id}"),
            t!("Workspace: {name}", name = name.clone()),
            I::Layers,
            Kind::Action,
            Run::Workspace(WorkspaceDo::Switch(id.clone())),
        );
        if *current {
            switch.detail = Some(t!("Showing now"));
        }
        push(true, switch);
        for (what, label, run) in [
            (
                "rename",
                t!("Rename workspace: {name}", name = name.clone()),
                WorkspaceDo::Rename(id.clone()),
            ),
            (
                "delete",
                t!("Delete workspace: {name}", name = name.clone()),
                WorkspaceDo::Delete(id.clone()),
            ),
        ] {
            let mut command = Command::new(
                format!("workspace-{what}-{id}"),
                label,
                if what == "rename" { I::Pencil } else { I::Trash },
                Kind::Action,
                Run::Workspace(run),
            );
            command.search_only = true;
            push(true, command);
        }
    }
}

/// Where a server's shares come in (`\\nas\photos`): only that server adds to them, renames, moves and deletes them.
#[derive(Clone, Copy)]
pub(super) struct Shares {
    /// The tab is in the list of them, or searches it.
    pub(super) listed: bool,
    /// Something in the selection is one.
    pub(super) chosen: bool,
}

/// Where the tab is, worked out once for every condition.
#[expect(clippy::struct_excessive_bools, reason = "each is one thing about the place")]
pub(super) struct Place {
    /// In the Recycle Bin (not a search of it).
    pub(super) bin: bool,
    /// A folder on disk.
    pub(super) in_folder: bool,
    /// Something in the selection is in a closed folder.
    pub(super) closed_items: bool,
    /// Whether the folder, or the selection, is a server's to change, or a phone's.
    pub(super) shares: Shares,
    /// What the tab lists.
    pub(super) listing: Listing,
    /// Whether the tab is in an archive that files can be added to.
    pub(super) adds_files: bool,
    /// Whether Windows keeps this account out of the folder.
    pub(super) closed: Closed,
    /// The other pane's folder, when things can go into it.
    pub(super) other: Option<Location>,
}

/// Whether files are listed: a folder's, a place's or a search's. This PC and the pages of plugins have none.
pub(super) fn lists_files(inputs: &Inputs) -> bool {
    !inputs.path.is_page() || inputs.listing.finding
}

impl Place {
    pub(super) fn of(inputs: &Inputs) -> Place {
        Place {
            bin: inputs.path.is_recycle_bin() && !inputs.listing.finding,
            in_folder: inputs.path.is_folder_path(),
            closed_items: inputs.chosen_entries.iter().any(is_closed),
            shares: Shares {
                listed: inputs.path.keeper().is_some(),
                chosen: inputs.chosen_entries.iter().any(|e| kept_by(e).is_some()),
            },
            listing: inputs.listing,
            adds_files: inputs.adds_files,
            closed: inputs.closed,
            other: inputs.other_pane.clone(),
        }
    }

    /// A folder where things can be made and changed: not inside an archive, nor a server's list of shares or a phone's of
    /// its storages.
    pub(super) fn writable(&self) -> bool {
        self.in_folder && !self.listing.in_archive && !self.shares.listed
    }

    /// Whether files can be put in what the tab shows: a folder where things can be made, or an archive that they can be
    /// added to.
    pub(super) fn takes_files(&self) -> bool {
        (self.writable() || self.adds_files) && !self.listing.finding && !self.shut()
    }

    /// Windows keeps this account out of the folder.
    pub(super) fn shut(&self) -> bool {
        self.closed.shut
    }
}

pub(super) fn menu(id: &str, label: impl Into<SharedString>, icon: IconName, event: MenuEvent) -> Command {
    Command::new(id, label, icon, Kind::Action, Run::Menu(event))
}
