//! The bar's menus as plain data, drawn by the menus' own view.
//!
//! A menu is a list of [`Node`]s. What a row does is its [`Run`]: a workspace command is `Run::Command`; what a dialog
//! or another part does is `Run::Ask(MenuEvent)`, passed on as a [`CommandBarEvent::Menu`](super::CommandBarEvent);
//! what only the bar knows how to do is a [`Pick`], carried as it is ([`Run::pick`]) and read back when the row comes
//! back. The bar draws these menus itself, not the shared `MenuHost`, which leaves a pick alone.

use super::facts::{Facts, Fold, Pair};
use crate::actions::BINDINGS;
use crate::components::menus::{Command, Entry, MenuEvent, NoCleanup, Node, Run, Task, key_text, why_not_clean_up};
use crate::components::settings::side_names;
use crate::explorer::NewKind;
use crate::kit::prelude::*;
use crate::{i18n, t};
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::grid::{TILE_SIZES, TileSize};
use glint_model::paths::{base_name, into_text};
use glint_model::store::ViewMode;
use glint_model::style::{Bar, BarAlign, BarEdge, BarFill, BarPart, BarShape, BarWords};

/// The first key bound to `action`, as menus word it ("Ctrl+Shift+N"; Delete is "Del"), from `actions::BINDINGS`.
pub fn keys_of(action: &dyn Action) -> Option<String> {
    BINDINGS
        .iter()
        .find(|binding| action.partial_eq(&*(binding.action)()))
        .map(|binding| key_text(binding.keys))
}

/// A tooltip: `template` translated ("Cut ({0})" is a catalog's text, so the shortcut can sit where the language
/// puts it), then `{0}`, `{1}`… replaced by the keys `BINDINGS` gives the actions.
pub fn keyed(template: &'static str, actions: &[&dyn Action]) -> SharedString {
    keyed_with(template, actions, &[])
}

/// [`keyed`] with `{name}` placeholders (a count, a file's name) too. Keys and values are filled in one pass, as `t!`
/// fills them, so a value with braces in it (a file named `x{b}.txt`) is never filled in again.
pub fn keyed_with(template: &'static str, actions: &[&dyn Action], vars: &[(&str, &str)]) -> SharedString {
    let keys: Vec<(String, String)> = actions
        .iter()
        .enumerate()
        .map(|(i, action)| (i.to_string(), keys_of(*action).unwrap_or_default()))
        .collect();
    let all: Vec<(&str, &str)> = keys
        .iter()
        .map(|(i, keys)| (i.as_str(), keys.as_str()))
        .chain(vars.iter().copied())
        .collect();
    glint_model::i18n::t(i18n::language(), template, &all)
        .into_owned()
        .into()
}

/// A row that runs a workspace action by `Pick`, showing the key the action has.
fn picked(label: SharedString, icon: IconName, pick: Pick, keys: Option<&dyn Action>) -> Entry {
    let mut entry = Entry::pick(label, icon, pick);
    entry.hint = keys.and_then(keys_of).map(SharedString::from);
    entry
}

/// What a row of the bar's own menus asks of the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Show hidden items, on or off.
    Hidden,
    /// The preview pane, on or off.
    Preview,
    /// The flat view of the folder (every file below it as one list), on or off.
    Flat,
    /// Two panes, or one.
    Dual,
    /// Highlight differences between the panes, on or off.
    ComparePanes,
    /// List, grid or columns for the tab (a disk usage map goes first).
    View(ViewMode),
    /// Tiles of this size, in the grid.
    Tiles(TileSize),
    /// Tiles one size up, in the grid.
    Larger,
    /// Tiles one size down, in the grid.
    Smaller,
    /// The command palette.
    Palette,
    /// The disk usage map, or back to the files.
    DiskUsage,
    /// Measure every folder's size here, or stop.
    FolderSizes,
    /// Copy the selection into the other pane's folder.
    CopyToOther,
    /// Move it there.
    MoveToOther,
    /// Go to the copied path.
    GoToCopied,
    /// The toolbar at this edge of the files.
    BarEdge(BarEdge),
    /// The toolbar at this side.
    BarAlign(BarAlign),
    /// A part of the toolbar, there or not.
    BarPart(BarPart),
    /// What the toolbar is: an island, a part of the window, a strip.
    BarShape(BarShape),
    /// What it is filled with.
    BarFill(BarFill),
    /// The toolbar's pictures alone, or with their words.
    BarIcons,
    /// The toolbar's section of Settings.
    BarSettings,
}

/// The toolbar's own menu (a right click on it): its place, its buttons and how it looks.
pub(super) fn place_menu(bar: Bar) -> Vec<Node> {
    let row = |label: SharedString, pick: Pick, on: bool| {
        let mut entry = Entry::pick(label, IconName::Check, pick).checked(on);
        entry.icon = None;
        Node::Item(entry)
    };
    let mut places: Vec<Node> = BarEdge::ALL
        .iter()
        .map(|&edge| row(i18n::translate(edge.name()), Pick::BarEdge(edge), bar.edge == edge))
        .collect();
    places.push(Node::Separator);
    let sides = side_names(BarAlign::ALL, BarAlign::name);
    places.extend(
        sides
            .into_iter()
            .map(|(align, name)| row(name, Pick::BarAlign(align), bar.align == align)),
    );
    let buttons = BarPart::ALL
        .iter()
        .map(|&part| row(i18n::translate(part.name()), Pick::BarPart(part), !bar.hides.has(part)))
        .collect();
    let mut looks: Vec<Node> = BarShape::ALL
        .iter()
        .map(|&shape| row(i18n::translate(shape.name()), Pick::BarShape(shape), bar.shape == shape))
        .collect();
    looks.push(Node::Separator);
    looks.extend(
        BarFill::ALL
            .iter()
            .map(|&fill| row(i18n::translate(fill.name()), Pick::BarFill(fill), bar.fill == fill)),
    );
    let menu = |label: SharedString, icon: IconName, items: Vec<Node>| Node::Menu {
        label,
        icon: Some(icon.into()),
        disabled: false,
        items,
    };
    vec![
        menu(t!("Position"), IconName::Move, places),
        menu(t!("Look"), IconName::Palette, looks),
        menu(t!("Buttons"), IconName::LayoutGrid, buttons),
        Node::Separator,
        row(t!("Icons only"), Pick::BarIcons, bar.words == BarWords::Icons),
        Node::Separator,
        Node::Item(Entry::pick(t!("Customize…"), IconName::Settings2, Pick::BarSettings)),
    ]
}

/// What New makes in the open folder: a folder, the quick folders (`quick`, the rows of `menus::quick::folder_rows`), a
/// text document, and the kinds of file Windows' New menu has (Word, Excel, a zip…). Each kind shows its own icon, as
/// in the folder's New menu.
pub(super) fn new_menu(kinds: &[NewKind], quick: Vec<Node>) -> Vec<Node> {
    let mut items = vec![Node::Item(Entry::command(
        t!("Folder"),
        IconName::FolderPlus,
        Command::NewFolder,
    ))];
    if !quick.is_empty() {
        items.extend(quick);
        items.push(Node::Separator);
    }
    items.push(Node::Item(Entry::ask(
        t!("Text document"),
        IconName::FileText,
        MenuEvent::NewTextDocument,
    )));
    if !kinds.is_empty() {
        items.push(Node::Separator);
    }
    items.extend(kinds.iter().map(|kind| {
        Node::Item(
            Entry::ask(
                SharedString::from(kind.name.clone()),
                IconName::FilePlus,
                MenuEvent::NewOfKind { ext: kind.ext.clone() },
            )
            .with_picture(kind.icon.as_deref()),
        )
    }));
    items
}

/// The grid's tile sizes, under the arrow by the view buttons: larger, smaller, then each size. `smaller` and `bigger`
/// are the sizes a step from `tile` either way.
pub(super) fn sizes_menu(tile: TileSize, smaller: TileSize, bigger: TileSize) -> Vec<Node> {
    let mut nodes = Vec::new();
    // A step that can't be taken is not offered.
    if bigger != tile {
        nodes.push(Node::Item(picked(
            t!("Larger tiles"),
            IconName::ZoomIn,
            Pick::Larger,
            Some(&crate::actions::GridLarger),
        )));
    }
    if smaller != tile {
        nodes.push(Node::Item(picked(
            t!("Smaller tiles"),
            IconName::ZoomOut,
            Pick::Smaller,
            Some(&crate::actions::GridSmaller),
        )));
    }
    if !nodes.is_empty() {
        nodes.push(Node::Separator);
    }
    nodes.extend(tile_rows(tile));
    nodes
}

/// One row for each tile size, the one in use checked.
fn tile_rows(tile: TileSize) -> Vec<Node> {
    TILE_SIZES
        .iter()
        .map(|spec| {
            let mut entry = picked(
                SharedString::from(glint_model::i18n::translate(i18n::language(), spec.label).to_string()),
                IconName::Check,
                Pick::Tiles(spec.size),
                (spec.size == TileSize::Medium).then_some(&crate::actions::GridReset),
            )
            .checked(spec.size == tile);
            entry.icon = None;
            Node::Item(entry)
        })
        .collect()
}

/// The window's switches, all of them whatever the bar still shows beside the menu's button (and narrower still, the
/// views too).
pub(super) fn view_menu(f: &Facts, fold: Fold) -> Vec<Node> {
    let mut nodes = Vec::new();
    // Where views can't be chosen (This PC) they are not offered.
    if fold >= Fold::Views && f.can_view() {
        for (view, label, maker) in [
            (
                ViewMode::List,
                t!("List"),
                Some::<&dyn Action>(&crate::actions::ListView),
            ),
            (
                ViewMode::Grid,
                t!("Grid, with thumbnails"),
                Some::<&dyn Action>(&crate::actions::GridView),
            ),
            (
                ViewMode::Photos,
                t!("Photos"),
                Some::<&dyn Action>(&crate::actions::PhotosView),
            ),
            (
                ViewMode::Columns,
                t!("Columns"),
                Some::<&dyn Action>(&crate::actions::ColumnsView),
            ),
        ] {
            let mut entry = picked(label, IconName::Check, Pick::View(view), maker).checked(f.view == Some(view));
            entry.icon = None;
            nodes.push(Node::Item(entry));
        }
    }
    // The sizes of tiles, which the arrow by the views holds while the bar is wider.
    if fold >= Fold::Sizes && f.can_view() && f.view.is_some_and(ViewMode::is_tiles) {
        nodes.push(Node::Menu {
            label: t!("Tile size"),
            icon: Some(IconName::LayoutGrid.into()),
            disabled: false,
            items: tile_rows(f.tile_size),
        });
    }
    if !nodes.is_empty() {
        nodes.push(Node::Separator);
    }
    nodes.extend(toggle_rows(f));
    nodes
}

/// The on/off rows: hidden items, the flat view (where it can be shown), preview pane, dual pane, compare panes.
fn toggle_rows(f: &Facts) -> Vec<Node> {
    let hidden: &dyn Action = &crate::actions::ToggleHidden;
    let rows = [
        (t!("Show hidden items"), Pick::Hidden, hidden, f.show_hidden),
        (t!("Flat view"), Pick::Flat, &crate::actions::FlatView, f.shows.flat),
        (
            t!("Preview pane"),
            Pick::Preview,
            &crate::actions::TogglePreview,
            f.show_preview,
        ),
        (t!("Dual pane"), Pick::Dual, &crate::actions::DualPane, f.panes.dual),
        (
            t!("Compare panes"),
            Pick::ComparePanes,
            &crate::actions::ComparePanes,
            f.panes.compare,
        ),
    ];
    rows.into_iter()
        // The flat view is for a folder (and the way back out of it).
        .filter(|(_, pick, _, _)| *pick != Pick::Flat || f.shows.flat || f.folder.can_flat)
        .map(|(label, pick, action, on)| {
            let mut entry = picked(label, IconName::Check, pick, Some(action)).checked(on);
            entry.icon = None;
            Node::Item(entry)
        })
        .collect()
}

/// The Compare row, for the pair that is chosen: none while there is no pair (it would only be greyed).
fn compare_row(pair: Option<&Pair>) -> Option<Node> {
    let pair = pair?;
    let mut entry = Entry::ask(
        t!(
            "Compare “{a}” and “{b}”",
            a = pair.left_name.as_str(),
            b = pair.right_name.as_str()
        ),
        IconName::GitCompareArrows,
        MenuEvent::Compare {
            left: pair.left.clone(),
            right: pair.right.clone(),
        },
    );
    entry.hint = keys_of(&crate::actions::CompareFiles).map(SharedString::from);
    Some(Node::Item(entry))
}

/// What the "…" button and its menu are called at `fold`.
pub(super) fn edits_name(fold: Fold) -> SharedString {
    if fold >= Fold::Edits {
        t!("Cut, copy, paste, rename, delete")
    } else {
        t!("More")
    }
}

/// What the "…" menu holds at `fold`: the copied path, the other pane's two and Compare, and at the narrowest the other
/// edits too. What can't apply here is not listed; a read-only place keeps its rows greyed (the note beside the island
/// says why). `copied_path` is whether there is one to go to.
pub(super) fn edits_menu(f: &Facts, fold: Fold, copied_path: bool) -> Vec<Node> {
    let (some, every) = (f.selected > 0, fold >= Fold::Edits);
    let mut nodes = Vec::new();
    if some && every {
        nodes.push(Node::Item(
            Entry::command(t!("Cut"), IconName::Scissors, Command::Cut).disabled(f.access.read_only),
        ));
        nodes.push(Node::Item(Entry::command(t!("Copy"), IconName::Copy, Command::Copy)));
    }
    if f.can_make() && every {
        nodes.push(Node::Item(
            Entry::command(t!("Paste"), IconName::ClipboardPaste, Command::Paste).disabled(f.access.read_only),
        ));
    }
    if copied_path {
        nodes.push(Node::Item(picked(
            t!("Go to copied path"),
            IconName::FolderInput,
            Pick::GoToCopied,
            Some(&crate::actions::GoToCopied),
        )));
    }
    if f.panes.other && some {
        nodes.push(Node::Item(picked(
            t!("Copy to the other pane"),
            IconName::CopyPlus,
            Pick::CopyToOther,
            None,
        )));
        nodes.push(Node::Item(
            picked(
                t!("Move to the other pane"),
                IconName::FolderOutput,
                Pick::MoveToOther,
                None,
            )
            .disabled(f.access.read_only),
        ));
    }
    if some {
        nodes.extend(compare_row(f.pair.as_ref()));
    }
    if some && every {
        nodes.push(Node::Separator);
        nodes.push(Node::Item(
            Entry::command(
                if f.selected > 1 {
                    t!("Rename {items}", items = plural(f.selected, "item"))
                } else {
                    t!("Rename")
                },
                IconName::PenLine,
                Command::Rename,
            )
            .disabled(f.access.read_only),
        ));
        nodes.push(Node::Item(
            Entry::command(t!("Delete"), IconName::Trash, Command::Delete)
                .danger(true)
                .disabled(f.access.read_only),
        ));
    }
    nodes
}

/// What the bar folds into the tools menu when it is narrow: the command palette, then Disk usage and Folder sizes.
fn folded_in(f: &Facts, fold: Fold, sizing: bool) -> Vec<Node> {
    let mut nodes = Vec::new();
    if fold >= Fold::Panes {
        nodes.push(Node::Item(picked(
            t!("Command palette"),
            IconName::Command,
            Pick::Palette,
            Some(&crate::actions::CommandPalette),
        )));
        nodes.push(Node::Separator);
    }
    if fold >= Fold::Disk {
        let before = nodes.len();
        if f.can_map() {
            nodes.push(Node::Item(picked(
                if f.shows.mapped {
                    t!("Back to the file list")
                } else {
                    t!("Disk usage")
                },
                IconName::LayoutDashboard,
                Pick::DiskUsage,
                None,
            )));
        }
        if f.can_size(sizing) {
            nodes.push(Node::Item(picked(
                if sizing {
                    t!("Stop calculating folder sizes")
                } else {
                    t!("Folder sizes")
                },
                IconName::HardDrive,
                Pick::FolderSizes,
                None,
            )));
        }
        if nodes.len() > before {
            nodes.push(Node::Separator);
        }
    }
    nodes
}

/// `nodes` without the headings that have nothing under them.
fn without_empty_headings(nodes: &[Node]) -> Vec<Node> {
    let mut kept: Vec<Node> = Vec::with_capacity(nodes.len());
    for (i, node) in nodes.iter().enumerate() {
        if matches!(node, Node::Heading(_)) && !matches!(nodes.get(i + 1), Some(Node::Item(_) | Node::Menu { .. })) {
            continue;
        }
        kept.push(node.clone());
    }
    kept
}

/// The tools for this folder or the selection, in one menu so the bar fits beside the preview pane. `selected` is the
/// selection in row order; `sizing` says folder sizes are being measured.
pub(super) fn tools_menu(f: &Facts, selected: &[FileEntry], fold: Fold, sizing: bool) -> Vec<Node> {
    // The menus' events carry paths as text.
    let paths: Vec<String> = selected.iter().map(|e| into_text(e.path.clone())).collect();
    let file = match selected {
        [one] if !one.dir => Some(into_text(one.path.clone())),
        _ => None,
    };
    let (in_folder, read_only) = (f.folder.in_folder, f.access.read_only);
    // The window's events name the folder as text.
    let folder = f.location.text().into_owned();
    // A row that can't apply here is left out, not greyed.
    let ask = |label: SharedString, icon: IconName, event: MenuEvent, applies: bool| {
        applies.then(|| Node::Item(Entry::ask(label, icon, event)))
    };
    let mut nodes = folded_in(f, fold, sizing);
    if in_folder {
        nodes.push(Node::Item(Entry::new(
            t!("Open in Terminal"),
            IconName::SquareTerminal,
            Run::Do(Task::OpenTerminal(f.location.clone())),
        )));
    }
    nodes.push(Node::Heading(t!("Inspect")));
    nodes.extend(compare_row(f.pair.as_ref()));
    nodes.extend(ask(
        t!("File X-Ray"),
        IconName::FingerprintPattern,
        MenuEvent::XRay {
            path: file.clone().unwrap_or_default(),
        },
        file.is_some(),
    ));
    nodes.extend(ask(
        t!("Recent changes in this folder"),
        IconName::FileClock,
        MenuEvent::Timeline { folder: folder.clone() },
        in_folder,
    ));
    // Everywhere: no folder.
    nodes.extend(ask(
        t!("Moved and deleted: where did a file go?"),
        IconName::ClockArrowLeft,
        MenuEvent::History { folder: String::new() },
        true,
    ));
    if in_folder {
        nodes.push(Node::Heading(t!("Clean up")));
        let why = why_not_clean_up(&f.location, f.location.in_archive_path(), f.access.closed, read_only);
        nodes.push(Node::Item(
            Entry::ask(
                t!("Clean up this folder…"),
                IconName::BrushCleaning,
                MenuEvent::Cleanup { folder },
            )
            .disabled_because(why.is_some(), why.map(NoCleanup::reason).as_ref()),
        ));
    }
    // Windows' Share takes files, not folders.
    if !f.access.bin && !selected.is_empty() && selected.iter().all(|e| !e.dir) {
        nodes.push(Node::Heading(t!("Share")));
        nodes.push(Node::Item(Entry::ask(
            t!("Share the selection…"),
            IconName::Share2,
            MenuEvent::Share { paths: paths.into() },
        )));
    }
    without_empty_headings(&nodes)
}

/// How many of the basket's items its menu lists before it says how many more there are.
const BASKET_LISTED: usize = 12;

/// The basket's menu: Move here, Copy here, Zip and Batch rename for what it holds, the list of what it holds (each
/// row takes its item out), and Empty. Move and Copy need a folder that can take them.
pub(super) fn basket_menu(items: &[String], f: &Facts) -> Vec<Node> {
    if items.is_empty() {
        return Vec::new();
    }
    // Move and Copy need a folder that can take them.
    let can_drop_here = f.folder.in_folder && !f.shows.find && !f.access.read_only;
    let mut nodes = Vec::new();
    if can_drop_here {
        nodes.push(Node::Item(Entry::ask(
            t!("Move here"),
            IconName::FolderInput,
            MenuEvent::BasketMove,
        )));
        nodes.push(Node::Item(Entry::ask(
            t!("Copy here"),
            IconName::Copy,
            MenuEvent::BasketCopy,
        )));
    }
    nodes.push(Node::Item(Entry::ask(
        t!("Zip"),
        IconName::Package,
        MenuEvent::BasketZip,
    )));
    nodes.push(Node::Item(Entry::ask(
        t!("Batch rename"),
        IconName::PenLine,
        MenuEvent::BasketRename,
    )));
    nodes.push(Node::Separator);
    let mut listed: Vec<Node> = items
        .iter()
        .take(BASKET_LISTED)
        .map(|path| {
            Node::Item(Entry::ask(
                t!("Take out “{name}”", name = base_name(path)),
                IconName::X,
                MenuEvent::BasketRemove { path: path.clone() },
            ))
        })
        .collect();
    if items.len() > BASKET_LISTED {
        listed.push(Node::Heading(t!("and {n} more", n = items.len() - BASKET_LISTED)));
    }
    nodes.push(Node::Menu {
        label: t!("What is in it ({n})", n = items.len()),
        icon: Some(IconName::List.into()),
        disabled: false,
        items: listed,
    });
    nodes.push(Node::Item(
        Entry::ask(t!("Empty the basket"), IconName::Trash, MenuEvent::BasketEmpty).danger(true),
    ));
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bars_new_menu_draws_each_kind_with_its_own_icon() {
        let kinds = [NewKind {
            ext: ".docx".into(),
            name: "Microsoft Word Document".into(),
            icon: Some(std::sync::Arc::new(glint_core::thumbs::Pixels {
                width: 1,
                height: 1,
                bgra: vec![0, 0, 0, 255],
            })),
            by_app: false,
        }];
        let nodes = new_menu(&kinds, Vec::new());
        let word = nodes.iter().find_map(|node| match node {
            Node::Item(entry) if entry.label.as_ref() == "Microsoft Word Document" => Some(entry),
            _ => None,
        });
        assert!(word.is_some_and(|entry| entry.picture.is_some()));
        // Folder and Text document are drawn with their icons.
        assert!(nodes.iter().all(|node| match node {
            Node::Item(entry) if entry.label.as_ref() == "Folder" || entry.label.as_ref() == "Text document" => {
                entry.picture.is_none() && entry.icon.is_some()
            }
            _ => true,
        }));
    }
}
