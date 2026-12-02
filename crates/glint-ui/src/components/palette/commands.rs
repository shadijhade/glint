//! What Ctrl+K lists and how it ranks it: the commands and the folders you use.
//!
//! Everything here is plain data and plain functions, so the ranking and the lists are tested without a
//! window. A [`Command`] says what it does as a [`Run`] value (not a closure), which the view carries out.

use crate::actions::{self, Binding};
use crate::components::menus::kinds::is_marks_file;
use crate::components::menus::{CompressFormat, MenuEvent};
use crate::explorer::{Drive, KnownId, TabId};
use crate::kit::prelude::*;
use crate::{i18n, t};
use glint_core::openers::Opener;
use glint_model::entries::{FileEntry, is_archive_file, is_archived, is_closed};
use glint_model::file_types::PreviewKind;
use glint_model::grid::{TILE_SIZES, TileSize, zoom_tiles};
use glint_model::groups::{GROUP_BYS, GroupBy};
use glint_model::paths::{
    GALLERY, RECENT, RECYCLE_BIN, THIS_PC, base_name, is_folder_path, is_gallery, is_recent, is_recycle_bin,
};
use glint_model::rank::{Visit, frecency, fuzzy_indices, fuzzy_score};
use glint_model::store::{RemoteConnection, SavedSearch, Theme};
use glint_model::text::trim;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// How many folders the list shows before anything is typed.
pub const FOLDERS_WHEN_EMPTY: usize = 6;
/// How many matches a query lists at most.
pub const MOST_MATCHES: usize = 40;

/// How many of the folders used most are offered.
const USED_FOLDERS: usize = 60;

/// Whether a result takes you somewhere or does something. The list groups by it when nothing is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A place: "Go to".
    Folder,
    /// A command: "Commands".
    Action,
}

/// Makes the GPUI action a command dispatches (the same makers `actions::BINDINGS` holds).
pub type ActionMaker = fn() -> Box<dyn Action>;

/// A change that has no action of its own.
#[derive(Clone, Debug)]
pub enum Change {
    /// Close every tab of the pane but this one.
    CloseOthers(TabId),
    /// A second tab of this folder.
    Duplicate(TabId),
    /// Show the folder in the other pane (opening the second pane first).
    SideBySide(String),
    /// Pin the folder to the sidebar, or take it off.
    TogglePin(String),
    /// Group the list by this.
    Group(GroupBy),
    /// Tiles of this size, in the grid.
    Tiles(TileSize),
    /// Dark or light theme.
    Theme(Theme),
    /// Every pane the same width again.
    EvenPanes,
    /// What isn't selected, and only that.
    InvertSelection,
    /// Get access to the tab's closed folder.
    GetAccess(TabId),
    /// The tab goes to the other pane.
    MoveTab(TabId),
}

/// What a workspace command does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceDo {
    /// Ask for a name and keep the window's layout under it.
    SaveAs,
    /// Put the workspace with this id on screen.
    Switch(String),
    /// Ask for another name for it.
    Rename(String),
    /// Ask, then forget it.
    Delete(String),
}

/// What choosing a result does. The view carries it out after closing the palette.
#[derive(Clone, Debug)]
pub enum Run {
    /// Open this folder in the active tab.
    Navigate(String),
    /// Open what was typed (a path, "~", "%APPDATA%"…) in the active tab.
    GoTo(String),
    /// Run an action, as its key would.
    Action(ActionMaker),
    /// Something with no action.
    Change(Change),
    /// What a menu item does: handed to the main window as if it were chosen from a menu
    /// ([`crate::workspace::run_menu_command`]).
    Menu(MenuEvent),
    /// A saved search: its folder opens in the active tab with its query searched.
    Saved(SavedSearch),
    /// A folder opened in an editor or a terminal found on this PC.
    OpenIn {
        /// The opener's id.
        opener: String,
        /// Its name, for the message when it fails.
        name: String,
        /// The folder.
        path: String,
    },
    /// A terminal in this folder (`terminal`).
    Terminal(String),
    /// File Explorer's own window on this folder.
    FileExplorer(String),
    /// The dialog that adds a remote connection.
    AddRemote,
    /// Named workspaces: saving the layout, switching to one, renaming, deleting (`sidebar::workspaces`).
    Workspace(WorkspaceDo),
    /// Windows' own Properties dialog for this path (`properties`).
    Properties(String),
    /// These text files rewritten as UTF-8, each read as detected, the originals recycled.
    ToUtf8(Vec<String>),
}

/// One line of the list.
#[derive(Clone, Debug)]
pub struct Command {
    /// Keys the list's rows (`folder:<lower-case path>`, `new-tab`…).
    pub id: String,
    /// The name; the part of it that matches what was typed is highlighted.
    pub label: SharedString,
    /// Shown dimmed after the label: a folder's path.
    pub detail: Option<SharedString>,
    /// Shown at the end: the keys, or "Enter copies".
    pub shortcut: Option<SharedString>,
    /// Its icon.
    pub icon: IconName,
    /// A Tailwind color name for the icon ("amber-500"), or the muted text color.
    pub tone: Option<&'static str>,
    /// A place or a command.
    pub kind: Kind,
    /// Ranking boost, e.g. how often a folder is opened.
    pub weight: f64,
    /// Listed only once something's typed: one of a set (each tile size), which would crowd the full list.
    pub search_only: bool,
    /// What choosing it does.
    pub run: Run,
}

impl Command {
    fn new(id: impl Into<String>, label: impl Into<SharedString>, icon: IconName, kind: Kind, run: Run) -> Self {
        Command {
            id: id.into(),
            label: label.into(),
            detail: None,
            shortcut: None,
            icon,
            tone: None,
            kind,
            weight: 0.,
            search_only: false,
            run,
        }
    }

    fn action(id: &str, label: impl Into<SharedString>, icon: IconName, maker: ActionMaker) -> Self {
        let mut command = Command::new(id, label, icon, Kind::Action, Run::Action(maker));
        command.shortcut = shortcut_of(maker);
        command
    }

    fn change(id: impl Into<String>, label: impl Into<SharedString>, icon: IconName, change: Change) -> Self {
        Command::new(id, label, icon, Kind::Action, Run::Change(change))
    }

    fn go(id: impl Into<String>, label: impl Into<SharedString>, icon: IconName, path: &str) -> Self {
        Command::new(id, label, icon, Kind::Action, Run::Navigate(path.to_string()))
    }
}

// ---- Keys ------------------------------------------------------------------------------------------------

/// A GPUI keystroke as the palette words it: `ctrl-shift-tab` is "Ctrl+Shift+Tab", `ctrl--` is "Ctrl+-".
pub fn describe_keys(keys: &str) -> String {
    let mut rest = keys;
    let mut parts: Vec<String> = Vec::new();
    for (prefix, name) in [("ctrl-", "Ctrl"), ("alt-", "Alt"), ("shift-", "Shift"), ("cmd-", "Win")] {
        if let Some(after) = rest.strip_prefix(prefix) {
            parts.push(name.to_string());
            rest = after;
        }
    }
    let mut key = rest.chars();
    let key = match (key.next(), key.next()) {
        (Some(only), None) => only.to_uppercase().collect::<String>(),
        (Some(first), Some(_)) => first.to_uppercase().chain(rest.chars().skip(1)).collect(),
        _ => String::new(),
    };
    parts.push(key);
    parts.join("+")
}

/// The first key bound to the action `maker` makes, worded for the list (`None` for an action without a key).
pub fn shortcut_of(maker: ActionMaker) -> Option<SharedString> {
    let name = maker().name();
    actions::BINDINGS
        .iter()
        .find(|binding: &&Binding| (binding.action)().name() == name)
        .map(|binding| SharedString::from(describe_keys(binding.keys)))
}

// ---- What the palette is built from --------------------------------------------------------------------

/// What the tab lists: search results, an archive's files or the flat view.
#[derive(Clone, Copy, Debug, Default)]
pub struct Listing {
    /// The tab shows a search's results.
    pub finding: bool,
    /// The tab is in an archive.
    pub in_archive: bool,
    /// The tab shows the flat view: every file below its folder as one list.
    pub flat: bool,
}

/// How the tab's folder can be shown, and how it is shown now.
#[derive(Clone, Copy, Debug, Default)]
pub struct View {
    /// The tab's folder can be shown flat.
    pub can_flat: bool,
    /// The tab shows the grid.
    pub grid: bool,
    /// The tab shows its disk usage map.
    pub mapped: bool,
}

/// A folder Windows keeps this account out of.
#[derive(Clone, Copy, Debug, Default)]
pub struct Closed {
    /// The tab's folder is one Windows keeps this account out of.
    pub shut: bool,
    /// Nothing of the closed folder was listed (`shut && !listing`): nothing to measure.
    pub unlisted: bool,
    /// Windows' Get access can open the closed folder (it isn't on another computer, nor refused).
    pub can_get_access: bool,
}

/// Where the tab can go in its history.
#[derive(Clone, Copy, Debug, Default)]
pub struct History {
    /// A closed tab can be brought back.
    pub can_reopen: bool,
    /// The tab can go back.
    pub can_back: bool,
    /// The tab can go forward.
    pub can_forward: bool,
}

/// What is selected in the tab.
#[derive(Clone, Copy, Debug, Default)]
pub struct Selection {
    /// Something is selected.
    pub chosen: bool,
    /// Something has the keyboard's focus in the list.
    pub focused: bool,
}

/// How the window's panes are laid out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Panes {
    /// Two panes are showing.
    pub dual: bool,
    /// The panes aren't of equal width (`dualSplit !== null`).
    pub uneven: bool,
}

/// The settings that change what is offered.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// Hidden items are shown.
    pub show_hidden: bool,
    /// The preview pane is shown.
    pub show_preview: bool,
    /// The dark theme is showing.
    pub dark: bool,
}

/// The state the list is built from, read once when the palette opens.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// The active tab's folder (`""` is This PC).
    pub path: String,
    /// What the tab lists.
    pub listing: Listing,
    /// How the tab's folder is shown.
    pub view: View,
    /// Whether the folder is closed to this account.
    pub closed: Closed,
    /// The tab's id.
    pub tab: Option<TabId>,
    /// How many tabs the active pane has.
    pub tabs: usize,
    /// The panes.
    pub panes: Panes,
    /// What the tab and the window can go back to.
    pub history: History,
    /// What is selected.
    pub selection: Selection,
    /// The settings that change what is offered.
    pub look: Look,
    /// Pinned folders, in the sidebar's order.
    pub pinned: Vec<String>,
    /// Home, Documents… with their paths.
    pub known: Vec<(KnownId, String)>,
    /// The drives.
    pub drives: Vec<Drive>,
    /// Remote connections.
    pub remotes: Vec<RemoteConnection>,
    /// How often and how lately folders were opened.
    pub visits: Vec<(String, Visit)>,
    /// The grid's tile size now.
    pub tile_size: Option<TileSize>,
    /// Now, in Unix milliseconds (for frecency).
    pub now: i64,
    /// The selected items, in the order the rows show them.
    pub chosen_entries: Vec<FileEntry>,
    /// The selected paths, in the order they were selected (`[...t.selection]`).
    pub selected: Vec<String>,
    /// The item the keyboard is on (`t.focus`).
    pub focus_path: Option<String>,
    /// The folder open in the other pane, when things can be copied or moved into it.
    pub other_pane: Option<String>,
    /// What Undo would take back, in a few words.
    pub undo: Option<String>,
    /// Files or folders are on the clipboard: Paste as link is offered.
    pub files_on_clipboard: bool,
    /// The two files Ctrl+M compares: path and name, left then right.
    pub pair: Option<((String, String), (String, String))>,
    /// The file an archive in the tab is in, when the tab is inside one (`archive.outer`).
    pub archive_outer: Option<String>,
    /// Saved searches (`savedSearches`).
    pub saved_searches: Vec<SavedSearch>,
    /// Named workspaces: id, name, and whether the window shows that layout now.
    pub workspaces: Vec<(String, String, bool)>,
    /// The editors and terminals found on this PC (read in the background).
    pub openers: Vec<Opener>,
    /// The tab is at the top of an archive file on disk (the archive's path is the tab's and its own outer), and
    /// whether that format holds one file only (`SINGLE_FILE`): what "Extract all" is offered for.
    pub archive_top: Option<ArchiveTop>,
    /// File Explorer's New menu kinds on this PC: extension with its dot, and name.
    pub new_kinds: Vec<(String, String)>,
}

/// The archive file a tab is at the top of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveTop {
    /// The archive file on disk (`archive.outer`).
    pub outer: String,
    /// Its format holds a single file (`SINGLE_FILE.includes(archive.format)`).
    pub single_file: bool,
}

/// The frecency of each folder visited. Made once per list, because looking through every visit for each folder offered
/// is slow with thousands of them.
struct UsedScores<'a>(HashMap<&'a str, f64>);

impl<'a> UsedScores<'a> {
    fn new(inputs: &'a Inputs) -> Self {
        let mut scores = HashMap::with_capacity(inputs.visits.len());
        for (path, visit) in &inputs.visits {
            // The first visit of each exact path counts.
            scores
                .entry(path.as_str())
                .or_insert_with(|| frecency(visit, inputs.now));
        }
        UsedScores(scores)
    }

    fn of(&self, path: &str) -> f64 {
        self.0.get(path).copied().unwrap_or(0.)
    }
}

/// The folders used most, best first.
fn used_folders(inputs: &Inputs, scores: &UsedScores, limit: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut ranked: Vec<(f64, &String)> = inputs
        .visits
        .iter()
        .map(|(path, _)| path)
        .filter(|path| seen.insert(path.to_lowercase()))
        .map(|path| (scores.of(path), path))
        .collect();
    // A stable sort, best first.
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.into_iter().take(limit).map(|(_, path)| path.clone()).collect()
}

/// The folders on offer: pinned, known, used, drives, remotes.
pub fn folders(inputs: &Inputs) -> Vec<Command> {
    let scores = UsedScores::new(inputs);
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Command> = Vec::new();
    let mut add = |path: &str, label: SharedString, icon: IconName, weight: f64, tone: Option<&'static str>| {
        let key = path.to_lowercase();
        if !seen.insert(key.clone()) {
            return;
        }
        let mut command = Command::new(
            format!("folder:{key}"),
            label,
            icon,
            Kind::Folder,
            Run::Navigate(path.to_string()),
        );
        command.detail = Some(path.to_string().into());
        command.tone = tone;
        command.weight = weight + (1. + scores.of(path)).log2();
        out.push(command);
    };
    for path in &inputs.pinned {
        add(path, base_name(path).to_string().into(), IconName::Pin, 1.5, None);
    }
    for (id, path) in &inputs.known {
        add(path, i18n::translate(id.name()), crate::kit::known_icon(*id), 0.5, None);
    }
    for path in used_folders(inputs, &scores, USED_FOLDERS) {
        add(
            &path,
            base_name(&path).to_string().into(),
            IconName::Folder,
            0.,
            Some("amber-500"),
        );
    }
    for drive in &inputs.drives {
        add(
            &drive.path,
            crate::explorer::drive_name(drive).into(),
            crate::kit::drive_icon(drive.kind),
            0.,
            None,
        );
    }
    for remote in &inputs.remotes {
        // A Windows share, at its own path.
        add(
            &remote.endpoint,
            remote.name.clone().into(),
            IconName::Server,
            0.5,
            None,
        );
    }
    for saved in &inputs.saved_searches {
        let place = if saved.folder.is_empty() {
            t!("every drive").to_string()
        } else {
            saved.folder.clone()
        };
        let mut command = Command::new(
            format!(
                "search:{place}
{}",
                saved.query
            ),
            saved.query.clone(),
            IconName::Search,
            Kind::Folder,
            Run::Saved(saved.clone()),
        );
        command.detail = Some(t!("Saved search in {place}", place = place));
        command.weight = 1.5;
        out.push(command);
    }
    out
}

/// [`actions_with`] without labels.
#[cfg(test)]
pub fn actions(inputs: &Inputs) -> Vec<Command> {
    actions_with(inputs, &[])
}

/// Every command that applies to what the active tab shows (the commands that have an action or a plain change here;
/// see the module notes of [`super`] for what waits for its part). `labels` has the names of the labels in Settings →
/// Files → Labels, in their order (`Label: Red`…).
pub fn actions_with(inputs: &Inputs, labels: &[String]) -> Vec<Command> {
    let path = inputs.path.as_str();
    // The Recycle Bin is a place, not a folder: what's done to folders isn't done to it.
    let bin = is_recycle_bin(path) && !inputs.listing.finding;
    let in_folder = is_folder_path(path);
    let writable = in_folder && !inputs.listing.in_archive;
    let can_grid = in_folder || bin || inputs.listing.finding;
    let grid = can_grid && inputs.view.grid;
    let place = Place::of(inputs);
    let mut out: Vec<Command> = Vec::new();
    let mut push = |condition: bool, command: Command| {
        if condition {
            out.push(command);
        }
    };

    let shape = match (can_grid, grid) {
        (false, _) => Shape::ListOnly,
        (true, false) => Shape::List,
        (true, true) => Shape::Grid,
    };
    find_and_view(inputs, bin, in_folder, shape, &mut push);
    tile_commands(inputs, can_grid, grid, &mut push);
    toggles_and_navigation(inputs, in_folder, &mut push);
    places_and_windows(inputs, path, bin, &mut push);
    tab_commands(inputs, &mut push);
    pane_commands(inputs, in_folder, &place, &mut push);
    file_commands(inputs, in_folder, &place, labels, &mut push);
    edit_commands(inputs, path, in_folder, writable, &mut push);
    basket_and_properties(inputs, writable, &place, &mut push);
    app_commands(inputs, &mut push);
    out
}

/// What a tab can be shown as.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// Only as a list: there is no grid to switch to.
    ListOnly,
    /// As a list now, and it could be a grid.
    List,
    /// As the grid.
    Grid,
}

/// Get access, Find, the Recycle Bin's selection, folder sizes, the list or grid, disk usage and Time Machine.
fn find_and_view(inputs: &Inputs, bin: bool, in_folder: bool, shape: Shape, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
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
                paths: inputs.selected.clone(),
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
        in_folder && !inputs.listing.finding && !inputs.closed.unlisted,
        menu(
            "sizes",
            t!("Calculate folder sizes"),
            I::HardDrive,
            MenuEvent::FolderSizes,
        ),
    );
    push(
        shape == Shape::Grid,
        Command::action("view-list", t!("Show as a list"), I::List, || {
            Box::new(actions::ListView)
        }),
    );
    push(
        shape == Shape::List,
        Command::action(
            "view-grid",
            t!("Show as a grid, with thumbnails"),
            I::LayoutGrid,
            || Box::new(actions::GridView),
        ),
    );
    push(
        in_folder && !inputs.listing.finding && !inputs.listing.in_archive,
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
        in_folder && !inputs.listing.finding && !inputs.listing.in_archive,
        Command::action("time-machine", t!("Time Machine scrubber"), I::RotateCcwClock, || {
            Box::new(actions::ToggleTimeMachine)
        }),
    );
}

/// Zoom, and each tile size (found once something is typed).
fn tile_commands(inputs: &Inputs, can_grid: bool, grid: bool, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    let tile = inputs.tile_size.unwrap_or(TileSize::Medium);
    push(
        grid && zoom_tiles(tile.as_str(), 1) != tile,
        Command::action("zoom-in", t!("Zoom in: larger tiles"), I::ZoomIn, || {
            Box::new(actions::GridLarger)
        }),
    );
    push(
        grid && zoom_tiles(tile.as_str(), -1) != tile,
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
                command.shortcut = Some("Ctrl+0".into());
            }
            push(true, command);
        }
    }
}

/// Quick Look, hidden items, the frozen order, the flat view, the preview pane and moving around.
fn toggles_and_navigation(inputs: &Inputs, in_folder: bool, push: &mut impl FnMut(bool, Command)) {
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
        inputs.tab.is_some() && !inputs.listing.finding && !inputs.listing.in_archive && !inputs.path.is_empty(),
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
            if inputs.look.show_preview {
                t!("Hide preview pane")
            } else {
                t!("Show preview pane")
            },
            I::PanelRight,
            || Box::new(actions::TogglePreview),
        ),
    );
    push(
        true,
        Command::action("refresh", t!("Refresh"), I::RotateCw, || Box::new(actions::Refresh)),
    );
    push(
        inputs.history.can_back,
        Command::action("back", t!("Back"), crate::kit::back_icon(), || Box::new(actions::Back)),
    );
    push(
        inputs.history.can_forward,
        Command::action("forward", t!("Forward"), crate::kit::forward_icon(), || {
            Box::new(actions::Forward)
        }),
    );
    push(
        in_folder,
        Command::action("up", t!("Up one folder"), I::ArrowUp, || Box::new(actions::Up)),
    );
}

/// The places to go to, then a new tab and a new window.
fn places_and_windows(inputs: &Inputs, path: &str, bin: bool, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(true, Command::go("this-pc", t!("This PC"), I::Monitor, THIS_PC));
    push(
        !is_recent(path),
        Command::go("recent", t!("Recent: the files opened lately"), I::Clock, RECENT),
    );
    push(
        !is_gallery(path),
        Command::go(
            "gallery",
            t!("Gallery: your photos and videos, by month"),
            I::Images,
            GALLERY,
        ),
    );
    push(
        !bin,
        Command::go("recycle-bin", t!("Recycle Bin"), I::Trash, RECYCLE_BIN),
    );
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
                path: inputs.path.clone(),
            },
        );
        command.shortcut = shortcut_of(|| Box::new(actions::NewWindow));
        command
    });
}

/// Closing, moving and switching tabs.
fn tab_commands(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        inputs.tabs > 1 || inputs.panes.dual,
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

/// The second pane: opening it, grouping, comparing, switching, swapping and sizing.
fn pane_commands(inputs: &Inputs, in_folder: bool, place: &Place, push: &mut impl FnMut(bool, Command)) {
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
                label = i18n::translate(spec.label).to_lowercase()
            )
        };
        push(
            true,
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
        inputs.panes.dual,
        Command::action("switch-pane", t!("Switch to the other pane"), I::ArrowRightLeft, || {
            Box::new(actions::OtherPane)
        }),
    );
    push(
        inputs.panes.dual,
        Command::action("swap-panes", t!("Swap panes"), I::ArrowLeftRight, || {
            Box::new(actions::SwapPanes)
        }),
    );
    push(
        in_folder && !inputs.listing.finding,
        Command::change(
            "open-other",
            if inputs.panes.dual {
                t!("Show this folder in the other pane")
            } else {
                t!("Show this folder side by side")
            },
            I::Columns2,
            Change::SideBySide(inputs.path.clone()),
        ),
    );
    push(
        place.other.is_some(),
        Command::new(
            "open-here",
            t!("Open the other pane's folder here"),
            I::FolderInput,
            Kind::Action,
            Run::Navigate(place.other.clone().unwrap_or_default()),
        ),
    );
    push(
        inputs.panes.dual && inputs.panes.uneven,
        Command::change("even-panes", t!("Even out the panes"), I::Columns2, Change::EvenPanes),
    );
}

/// What is done to the files: share, extract, copy to the other pane, marks, tools.
fn file_commands(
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
    for command in marks(inputs, place, labels) {
        push(true, command);
    }
    for command in marks_files(inputs, place) {
        push(true, command);
    }
    push(
        in_folder,
        Command::action("copy-path", t!("Copy this folder's path"), I::ClipboardCopy, || {
            Box::new(actions::CopyPath)
        }),
    );
    for command in tools(inputs, place) {
        push(true, command);
    }
}

/// Pin, select, rename and what New makes.
fn edit_commands(inputs: &Inputs, path: &str, in_folder: bool, writable: bool, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    let pinned = inputs.pinned.iter().any(|p| p == path);
    push(
        in_folder,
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
    push(
        in_folder || inputs.listing.finding,
        Command::change(
            "invert-selection",
            t!("Invert selection"),
            I::ListChecks,
            Change::InvertSelection,
        ),
    );
    push(
        writable && !inputs.listing.finding && !inputs.closed.shut,
        Command::action(
            "batch-rename",
            if inputs.selection.chosen {
                t!("Rename the selected items")
            } else {
                t!("Rename items in this folder")
            },
            I::PenLine,
            || Box::new(actions::BatchRename),
        ),
    );
    push(
        writable && !inputs.listing.finding && !inputs.closed.shut,
        Command::action("new-folder", t!("New folder"), I::FolderPlus, || {
            Box::new(actions::NewFolder)
        }),
    );
    push(
        writable && !inputs.listing.finding && !inputs.closed.shut,
        menu(
            "new-file",
            t!("New text document"),
            I::FilePlus,
            MenuEvent::NewTextDocument,
        ),
    );
    for (ext, name) in &inputs.new_kinds {
        push(
            writable && !inputs.listing.finding && !inputs.closed.shut,
            menu(
                &format!("new-{ext}"),
                t!("New {kind}", kind = name),
                I::FilePlus,
                MenuEvent::NewOfKind { ext: ext.clone() },
            ),
        );
    }
    push(
        writable && !inputs.listing.finding && !inputs.closed.shut,
        Command::new(
            "paste-queued",
            t!("Paste with the copy queue: pause, resume, and each copy checked"),
            I::ClipboardPaste,
            Kind::Action,
            Run::Menu(MenuEvent::PasteQueued {
                folder: inputs.path.clone(),
            }),
        ),
    );
}

/// The basket, Paste as link, inspecting and cleaning, then Properties and the theme.
fn basket_and_properties(inputs: &Inputs, writable: bool, place: &Place, push: &mut impl FnMut(bool, Command)) {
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
    push(
        inputs.selection.chosen && !inputs.listing.in_archive,
        Command::new(
            "add-to-basket",
            t!("Add to basket: gather the selection to move, copy, zip or rename together"),
            I::Package,
            Kind::Action,
            Run::Menu(MenuEvent::BasketAdd {
                paths: inputs.selected.clone(),
            }),
        ),
    );
    push(
        writable && !inputs.listing.finding && !inputs.closed.shut && inputs.files_on_clipboard,
        Command::new(
            "paste-as-link",
            t!("Paste as link: a junction, hardlink or shortcut to what was copied"),
            I::Link,
            Kind::Action,
            Run::Menu(MenuEvent::PasteAsLink {
                folder: inputs.path.clone(),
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
        writable,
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
}

/// Undo, Settings, shortcuts, remote connections and workspaces.
fn app_commands(inputs: &Inputs, push: &mut impl FnMut(bool, Command)) {
    use IconName as I;
    push(
        inputs.undo.is_some(),
        Command::action(
            "undo",
            t!("Undo the {label}", label = inputs.undo.clone().unwrap_or_default()),
            I::Undo2,
            || Box::new(actions::Undo),
        ),
    );
    push(
        true,
        Command::action("settings", t!("Settings"), I::Settings, || {
            Box::new(actions::OpenSettings)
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
        Command::new(
            "add-remote",
            t!("Add a remote connection"),
            I::PlugZap,
            Kind::Action,
            Run::AddRemote,
        ),
    );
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

// ---- The commands that do things to files, and the tools ----------------------------------------------

/// Where the tab is, worked out once for every condition.
struct Place {
    /// In the Recycle Bin (not a search of it).
    bin: bool,
    /// A folder on disk.
    in_folder: bool,
    /// Something in the selection is in a closed folder.
    closed_items: bool,
    /// What the tab lists.
    listing: Listing,
    /// Whether Windows keeps this account out of the folder.
    closed: Closed,
    /// The other pane's folder, when things can go into it.
    other: Option<String>,
}

impl Place {
    fn of(inputs: &Inputs) -> Place {
        let path = inputs.path.as_str();
        Place {
            bin: is_recycle_bin(path) && !inputs.listing.finding,
            in_folder: is_folder_path(path),
            closed_items: inputs.chosen_entries.iter().any(is_closed),
            listing: inputs.listing,
            closed: inputs.closed,
            other: inputs.other_pane.clone(),
        }
    }

    /// A folder where things can be made and changed: on disk, not inside an archive.
    fn writable(&self) -> bool {
        self.in_folder && !self.listing.in_archive
    }

    /// Windows keeps this account out of the folder.
    fn shut(&self) -> bool {
        self.closed.shut
    }
}

fn menu(id: &str, label: impl Into<SharedString>, icon: IconName, event: MenuEvent) -> Command {
    Command::new(id, label, icon, Kind::Action, Run::Menu(event))
}

/// Whether "Convert the selected text files to UTF-8" is offered: a selection of text files, none a folder or inside an
/// archive.
pub fn converts_to_utf8(entries: &[FileEntry]) -> bool {
    !entries.is_empty()
        && entries.iter().all(|e| {
            !e.dir && !is_archived(e) && glint_model::file_types::kind_of(e).preview == Some(PreviewKind::Text)
        })
}

fn paths_of(entries: &[FileEntry]) -> Vec<String> {
    entries.iter().map(|e| e.path.clone()).collect()
}

/// "Share", and what the selection can be turned into: compressed, extracted, converted,
/// encrypted, cleaned, merged, subtitled…
fn share_and_files(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    let entries = inputs.chosen_entries.as_slice();
    let all = paths_of(entries);
    let on_disk_only = !inputs.listing.in_archive && !place.closed_items && !place.bin;
    let mut out: Vec<Command> = Vec::new();
    let mut add = |condition: bool, command: Command| {
        if condition {
            out.push(command);
        }
    };
    // Windows' Share takes files, not folders.
    add(
        on_disk_only && !entries.is_empty() && entries.iter().all(|e| !e.dir),
        menu(
            "share",
            t!("Share the selection…"),
            I::Share2,
            MenuEvent::Share { paths: all.clone() },
        ),
    );
    add(
        on_disk_only && !entries.is_empty(),
        menu(
            "compress",
            t!("Compress the selection to a zip file"),
            I::FileArchive,
            MenuEvent::Compress {
                paths: all.clone(),
                format: CompressFormat::Zip,
            },
        ),
    );
    if let [one] = entries {
        add(
            is_archive_file(one) && !inputs.listing.in_archive && !place.closed_items,
            menu(
                "extract",
                t!("Extract “{name}” here", name = one.name),
                I::ArchiveRestore,
                MenuEvent::ExtractHere { path: one.path.clone() },
            ),
        );
    }
    add(
        converts_to_utf8(entries),
        Command::new(
            "to-utf8",
            t!("Convert the selected text files to UTF-8 (old Arabic, Cyrillic and other encodings)"),
            I::FileCheck,
            Kind::Action,
            Run::ToUtf8(all.clone()),
        ),
    );
    out
}

/// The marks of the selection: a label, tags, a comment, copied, pasted or cleared. They are
/// the menus' own events, which the workspace hands to `marking`.
fn marks(inputs: &Inputs, place: &Place, labels: &[String]) -> Vec<Command> {
    use IconName as I;
    if !inputs.selection.chosen || inputs.listing.in_archive || place.bin {
        return Vec::new();
    }
    let paths = inputs.selected.clone();
    let with_key = |mut command: Command, key: Option<SharedString>| {
        command.shortcut = key;
        command
    };
    let mut out: Vec<Command> = Vec::new();
    for (index, name) in labels.iter().enumerate() {
        let key = actions::BINDINGS
            .iter()
            .find(|b| {
                (b.action)()
                    .as_any()
                    .downcast_ref::<actions::LabelSelection>()
                    .is_some_and(|l| l.index == index)
            })
            .map(|b| SharedString::from(describe_keys(b.keys)));
        out.push(with_key(
            menu(
                &format!("label-{index}"),
                t!("Label: {name}", name = name),
                I::Bookmark,
                MenuEvent::SetLabel {
                    paths: paths.clone(),
                    label: Some(name.clone()),
                },
            ),
            key,
        ));
    }
    let key_of = |maker: ActionMaker| shortcut_of(maker);
    out.push(with_key(
        menu(
            "label-none",
            t!("No label"),
            I::X,
            MenuEvent::SetLabel {
                paths: paths.clone(),
                label: None,
            },
        ),
        key_of(|| Box::new(actions::ClearLabel)),
    ));
    out.push(with_key(
        menu(
            "edit-tags",
            t!("Edit tags…"),
            I::Tag,
            MenuEvent::EditTags { paths: paths.clone() },
        ),
        key_of(|| Box::new(actions::EditTags)),
    ));
    out.push(with_key(
        menu(
            "edit-comment",
            t!("Edit comment…"),
            I::PenLine,
            MenuEvent::EditComment { paths: paths.clone() },
        ),
        key_of(|| Box::new(actions::EditComment)),
    ));
    // The item the keyboard is on, else the first selected.
    if let Some(path) = inputs.focus_path.clone().or_else(|| paths.first().cloned()) {
        out.push(menu(
            "copy-marks",
            t!("Copy marks"),
            I::Copy,
            MenuEvent::CopyMarks { path },
        ));
    }
    out.push(menu(
        "paste-marks",
        t!("Paste marks"),
        I::ClipboardPaste,
        MenuEvent::PasteMarks { paths: paths.clone() },
    ));
    out.push(menu(
        "clear-marks",
        t!("Clear marks"),
        I::BrushCleaning,
        MenuEvent::ClearMarks { paths },
    ));
    out
}

/// Import marks… and Export marks…. Import is always offered, with the file when exactly one
/// marks file on disk is selected (named like one: nothing is read); Export is for a folder on this PC, the selected one
/// else the one the tab shows.
fn marks_files(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    let on_disk = !inputs.listing.in_archive && !place.bin && !place.closed_items;
    let source = match inputs.chosen_entries.as_slice() {
        [only] if on_disk && !only.dir && !is_archived(only) && is_marks_file(&only.name) => Some(only.path.clone()),
        _ => None,
    };
    let mut import = menu(
        "import-marks",
        t!("Import marks…"),
        I::FileUp,
        MenuEvent::ImportMarks { source },
    );
    import.detail = Some(t!("From XYplorer's tag.dat or a Glint marks file"));
    let mut out = vec![import];
    if place.in_folder && !inputs.listing.in_archive && !place.bin && !inputs.listing.finding {
        let folder = match inputs.chosen_entries.as_slice() {
            [only] if only.dir && !is_archived(only) => only.path.clone(),
            _ => inputs.path.clone(),
        };
        let mut export = menu(
            "export-marks",
            t!("Export marks…"),
            I::FileDown,
            MenuEvent::ExportMarks { folder },
        );
        export.detail = Some(t!("Labels, tags and comments into one file, for XYplorer too"));
        out.push(export);
    }
    out
}

/// Copy or move the selection into the folder of the other pane.
fn to_the_other_pane(inputs: &Inputs, place: &Place) -> Vec<Command> {
    let mut out = Vec::new();
    if place.other.is_none() || !inputs.selection.chosen {
        return out;
    }
    if !place.bin {
        out.push(menu(
            "copy-other",
            t!("Copy the selection to the other pane"),
            IconName::CopyPlus,
            MenuEvent::CopyToOtherPane {
                paths: inputs.selected.clone(),
                moving: false,
            },
        ));
    }
    if !inputs.listing.in_archive && !place.shut() && !place.bin {
        out.push(menu(
            "move-other",
            t!("Move the selection to the other pane"),
            IconName::FolderOutput,
            MenuEvent::CopyToOtherPane {
                paths: inputs.selected.clone(),
                moving: true,
            },
        ));
    }
    out
}

/// Terminal, editors, File Explorer.
fn tools(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    let path = inputs.path.as_str();
    let mut out: Vec<Command> = Vec::new();
    if place.writable() && !place.shut() {
        out.push(Command::new(
            "terminal",
            t!("Open in Terminal"),
            I::SquareTerminal,
            Kind::Action,
            Run::Terminal(path.to_string()),
        ));
    }
    if place.writable() && !place.shut() {
        for opener in &inputs.openers {
            out.push(Command::new(
                format!("open-in-{}", opener.id),
                t!("Open this folder in {name}", name = opener.name),
                if opener.terminal { I::SquareTerminal } else { I::Code },
                Kind::Action,
                Run::OpenIn {
                    opener: opener.id.to_string(),
                    name: opener.name.to_string(),
                    path: path.to_string(),
                },
            ));
        }
    }
    if let Some(archive) = &inputs.archive_outer {
        out.push(menu(
            "explorer-archive",
            t!("Show the archive in File Explorer"),
            I::FileArchive,
            MenuEvent::RevealArchive {
                archive: archive.clone(),
            },
        ));
    }
    if place.writable() {
        out.push(Command::new(
            "explorer",
            t!("Open in File Explorer"),
            I::FolderSearch,
            Kind::Action,
            Run::FileExplorer(path.to_string()),
        ));
    }
    out
}

/// X-Ray, comparing, the folder's history and cleaning up.
fn inspect_and_clean(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    let folder = inputs.path.clone();
    let on_disk_only = !inputs.listing.in_archive;
    let here = place.writable() && !place.shut();
    let mut out: Vec<Command> = Vec::new();
    let mut add = |condition: bool, command: Command| {
        if condition {
            out.push(command);
        }
    };
    let xray = inputs.focus_path.clone().or_else(|| inputs.selected.first().cloned());
    add(
        on_disk_only && !place.closed_items && xray.is_some(),
        menu(
            "file-xray",
            t!("File X-Ray"),
            I::FingerprintPattern,
            MenuEvent::XRay {
                path: xray.unwrap_or_default(),
            },
        ),
    );
    if let Some(((_, left), (_, right))) = &inputs.pair {
        add(
            true,
            Command::action(
                "compare-files",
                t!("Compare “{left}” and “{right}”", left = left, right = right),
                I::GitCompareArrows,
                || Box::new(actions::CompareFiles),
            ),
        );
    }
    add(
        here,
        menu(
            "timeline",
            t!("Recent changes in this folder"),
            I::FileClock,
            MenuEvent::Timeline { folder: folder.clone() },
        ),
    );
    add(
        true,
        Command::action(
            "history",
            t!("Moved and deleted: where did a file go?"),
            I::ClockArrowLeft,
            || Box::new(actions::ShowHistory { query: String::new() }),
        ),
    );
    add(
        here,
        menu(
            "cleanup",
            t!("Clean up this folder: build output and package caches"),
            I::BrushCleaning,
            MenuEvent::Cleanup { folder: folder.clone() },
        ),
    );
    out
}

/// [`all_with`] without labels.
#[cfg(test)]
pub fn all(inputs: &Inputs) -> Vec<Command> {
    all_with(inputs, &[])
}

/// Everything the palette offers: the folders, then the commands. `labels` has the labels' names (see
/// [`actions_with`]).
pub fn all_with(inputs: &Inputs, labels: &[String]) -> Vec<Command> {
    let mut commands = folders(inputs);
    commands.extend(actions_with(inputs, labels));
    commands
}

// ---- Ranking -------------------------------------------------------------------------------------------

/// Typed text that's a location rather than a search: `C:\…`, `\\server`, `~`, `%APPDATA%`, `.\…`.
pub fn looks_like_path(text: &str) -> bool {
    let text = trim(text);
    let mut chars = text.chars();
    let Some(first) = chars.next() else { return false };
    let second = chars.next();
    if first.is_ascii_alphabetic() && second == Some(':') {
        // `c:` alone, `c:\`, `c:/` and `c:\anything`.
        return true;
    }
    if text.starts_with("\\\\") || first == '~' || first == '%' {
        return true;
    }
    // `.\`, `./`, `..\`, `../`.
    let after_dots = text.strip_prefix("..").or_else(|| text.strip_prefix('.'));
    after_dots.is_some_and(|rest| rest.starts_with(['\\', '/']))
}

/// The commands that match `query`, best first, as the list shows them (without "Go to"; see
/// [`results`]).
///
/// Nothing typed: the folders used most, then every command. Otherwise a match in the label counts more than
/// one only in a folder's path, where the letters typed must be close together (in a long path they'd turn up
/// anywhere).
pub fn rank(commands: &[Command], query: &str) -> Vec<Command> {
    let q = trim(query);
    if q.is_empty() {
        let mut folders: Vec<&Command> = commands.iter().filter(|c| c.kind == Kind::Folder).collect();
        folders.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        // Then the actions, in the order they were declared.
        let actions = commands.iter().filter(|c| c.kind == Kind::Action && !c.search_only);
        return folders
            .into_iter()
            .take(FOLDERS_WHEN_EMPTY)
            .chain(actions)
            .cloned()
            .collect();
    }
    let mut scored: Vec<(f64, &Command)> = commands
        .iter()
        .filter_map(|c| {
            let by_label = fuzzy_score(q, &c.label, false);
            let by_detail = c.detail.as_ref().and_then(|d| fuzzy_score(q, d, true));
            let score = match (by_label, by_detail) {
                (Some(label), _) => label + 2.,
                (None, Some(detail)) => detail - 1.,
                (None, None) => return None,
            };
            Some((score + c.weight, c))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().take(MOST_MATCHES).map(|(_, c)| c.clone()).collect()
}

/// The "Go to <text>" row for typed text that looks like a path.
pub fn go_row(text: &str) -> Command {
    Command::new(
        "go",
        t!("Go to {path}", path = text),
        IconName::CornerDownLeft,
        Kind::Action,
        Run::GoTo(text.to_string()),
    )
}

/// What the list shows for `query`: [`rank`]'s matches, with "Go to" first when the text looks like a path.
pub fn results(commands: &[Command], query: &str) -> Vec<Command> {
    let q = trim(query);
    let found = rank(commands, q);
    if !looks_like_path(q) {
        return found;
    }
    std::iter::once(go_row(q)).chain(found).collect()
}

/// The byte ranges of `text` that `query` matched, merged where letters touch: what to highlight. Empty when
/// nothing is typed or nothing matches. `tight` is for a folder's path.
pub fn highlight_ranges(text: &str, query: &str, tight: bool) -> Vec<Range<usize>> {
    let q = trim(query);
    if q.is_empty() {
        return Vec::new();
    }
    let Some(indices) = fuzzy_indices(q, text, tight) else {
        return Vec::new();
    };
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for at in indices {
        // `fuzzy_indices` gives byte offsets of characters, each on a boundary.
        let Some(ch) = text.get(at..).and_then(|rest| rest.chars().next()) else {
            continue;
        };
        let end = at + ch.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == at => last.end = end,
            _ => ranges.push(at..end),
        }
    }
    ranges
}
