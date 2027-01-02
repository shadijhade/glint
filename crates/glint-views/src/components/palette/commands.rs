//! What Ctrl+K lists and how it ranks it: the commands and the folders you use.
//!
//! Everything here is plain data and plain functions, so the ranking and the lists are tested without a
//! window. A [`Command`] says what it does as a [`Run`] value (not a closure), which the view carries out.

mod files;
mod groups;

use super::select::Shown;
use crate::components::keyed::keys_of;
use crate::components::menus::{self, HiddenRow, MenuEvent};
use crate::components::settings::pages;
use crate::explorer::{Drive, EarlierStep, JobKind, KnownId, TabId, UndoId, UndoWhat, droppable};
use crate::kit::prelude::*;
use crate::plugins::Opens;
use crate::{i18n, t};
use glint_core::openers::Opener;
use glint_model::custom::CustomCommand;
use glint_model::entries::{FileEntry, FoldersAt, SortKey};
use glint_model::grid::TileSize;
use glint_model::groups::GroupBy;
use glint_model::i18n::Language;
use glint_model::location::Location;
use glint_model::paths::path_key;
use glint_model::plugins::Plugin;
use glint_model::rank::{Visit, are_initials, begins_word, frecency, fuzzy_indices, fuzzy_score, is_meant};
use glint_model::store::{PreviewPlace, RemoteConnection, SavedSearch, Theme, ViewMode};
use glint_model::text::{fold, trim};
use groups::{
    Place, Shape, app_commands, basket_and_properties, edit_commands, file_commands, find_and_view, lists_files,
    pane_commands, places_and_windows, tab_commands, tile_commands, toggles_and_navigation,
};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How many folders the list shows before anything is typed, above the commands.
pub const FOLDERS_WHEN_EMPTY: usize = 6;
/// How many matches a query lists at most.
pub const MOST_MATCHES: usize = 40;
/// How many settings a query lists at most.
const MOST_SETTINGS: usize = 4;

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
    /// Pin the folder to the sidebar, or take it off.
    TogglePin(Location),
    /// Group the list by this.
    Group(GroupBy),
    /// Sort the tab by this key, in the key's usual order.
    Sort(SortKey),
    /// Sort the tab by the key it is sorted by: up (false) or down (true).
    SortOrder(bool),
    /// Put the tab's folders before its files, after them or among them.
    FoldersAt(FoldersAt),
    /// Tiles of this size, in the grid.
    Tiles(TileSize),
    /// Dark or light theme.
    Theme(Theme),
    /// Settings, at the wallpapers.
    ChooseWallpaper,
    /// Glint's wallpaper shown (true) or hidden.
    Wallpaper(bool),
    /// The next of the wallpapers that take turns.
    NextWallpaper,
    /// Every pane the same room again.
    EvenPanes,
    /// The group in front goes to the sidebar.
    PinGroup(TabId),
    /// What isn't selected, and only that.
    InvertSelection,
    /// The group that the focused item is in.
    SelectGroup,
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
    Navigate(Location),
    /// Show this open tab.
    Tab(TabId),
    /// Bring this closed tab back.
    Reopen {
        /// The id it is known by ([`closed_tabs`](crate::explorer::Explorer::closed_tabs)).
        id: TabId,
        /// The folder it showed.
        place: Location,
    },
    /// Open what was typed (a path, "~", "%APPDATA%"…) in the active tab.
    GoTo(String),
    /// Run an action, as its key would.
    Action(ActionMaker),
    /// Something with no action.
    Change(Change),
    /// What a menu item does, told to the window as if it were chosen from a menu ([`crate::components::menus::run`]).
    Menu(MenuEvent),
    /// What a row of a menu does that Settings hide there.
    Row(menus::Run),
    /// Select the items of the folder shown that fit this
    /// ([`select_matching`](crate::explorer::Explorer::select_matching)).
    Select {
        /// What they fit.
        query: String,
        /// The time they were counted at.
        now: i64,
        /// Those that are selected already stay selected.
        add: bool,
    },
    /// A saved search: its folder opens in the active tab with its query searched.
    Saved(SavedSearch),
    /// A folder opened in an editor or a terminal found on this PC.
    OpenIn {
        /// The opener's id.
        opener: String,
        /// Its name, for the message when it fails.
        name: String,
        /// The folder.
        path: PathBuf,
    },
    /// A terminal in this folder (`terminal`).
    Terminal(Location),
    /// File Explorer's own window on this folder.
    FileExplorer(Location),
    /// The dialog that adds a remote connection.
    AddRemote,
    /// One of the last things done, taken back by itself.
    Undo(UndoId),
    /// Named workspaces: saving the layout, switching to one, renaming, deleting (`sidebar::workspaces`).
    Workspace(WorkspaceDo),
    /// Windows' own Properties dialog for this path (`properties`).
    Properties(PathBuf),
    /// These text files rewritten as UTF-8, each read as detected, the originals recycled.
    ToUtf8(Vec<String>),
    /// This file, as a double click opens it.
    Open(PathBuf),
    /// Something that a plugin found, which its code shows a page about.
    Function {
        /// The plugin.
        plugin: Box<Plugin>,
        /// What it is called.
        title: SharedString,
        /// What the code does.
        function: Arc<dyn Opens>,
    },
    /// The keyword of a plugin's search goes into the box, and the palette stays. Before the person agreed to the plugin,
    /// they are asked.
    Keyword {
        /// The plugin's id.
        plugin: String,
        /// What it is called.
        title: SharedString,
        /// The keyword.
        keyword: String,
    },
    /// A setting: its page opens, with its row marked.
    Setting(&'static pages::Entry),
}

/// One line of the list.
#[derive(Clone, Debug)]
pub struct Command {
    /// Keys the list's rows (`folder:<lower-case path>`, `new-tab`…).
    pub id: String,
    /// The name; the part of it that matches what was typed is highlighted.
    pub label: SharedString,
    /// The name in English when the interface speaks another language and it differs ("Dual pane: two folders
    /// side by side" for 双窗格：两个文件夹并排): typed, it finds the command too ([`all_with`] fills it in).
    pub english: Option<SharedString>,
    /// Shown dimmed after the label: a folder's path.
    pub detail: Option<SharedString>,
    /// Shown at the end: the keys, or "Enter copies".
    pub shortcut: Option<SharedString>,
    /// Its icon.
    pub icon: IconName,
    /// A place or a command.
    pub kind: Kind,
    /// Ranking boost, e.g. how often a folder is opened.
    pub weight: f64,
    /// Listed only once something's typed: one of a set (each tile size), which would crowd the full list.
    pub search_only: bool,
    /// The words that a plugin found it for, where the text in the box has more.
    pub found_for: Option<SharedString>,
    /// What choosing it does.
    pub run: Run,
}

impl Command {
    pub(super) fn new(
        id: impl Into<String>,
        label: impl Into<SharedString>,
        icon: IconName,
        kind: Kind,
        run: Run,
    ) -> Self {
        Command {
            id: id.into(),
            label: label.into(),
            english: None,
            detail: None,
            shortcut: None,
            icon,
            kind,
            weight: 0.,
            search_only: false,
            found_for: None,
            run,
        }
    }

    fn action(id: &str, label: impl Into<SharedString>, icon: IconName, maker: ActionMaker) -> Self {
        let mut command = Command::new(id, label, icon, Kind::Action, Run::Action(maker));
        command.shortcut = keys_of(&*maker());
        command
    }

    fn change(id: impl Into<String>, label: impl Into<SharedString>, icon: IconName, change: Change) -> Self {
        Command::new(id, label, icon, Kind::Action, Run::Change(change))
    }

    fn go(id: impl Into<String>, label: impl Into<SharedString>, icon: IconName, place: Location) -> Self {
        Command::new(id, label, icon, Kind::Action, Run::Navigate(place))
    }
}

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
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The tab's folder can be shown flat.
    pub can_flat: bool,
    /// The view the tab shows it in.
    pub mode: ViewMode,
    /// The sorts by size that it has: by what is taken up on the disk too, where that is said.
    pub size_sorts: &'static [SortKey],
    /// The sorts by what its pictures and videos say of themselves, where it has some.
    pub media_sorts: &'static [SortKey],
    /// Where its folders are among its files. None where there are never any.
    pub folders_at: Option<FoldersAt>,
    /// The tab shows its disk usage map.
    pub mapped: bool,
    /// That map, or Time Machine, is on screen in the place of the files.
    pub covered: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            can_flat: false,
            mode: ViewMode::List,
            size_sorts: &[SortKey::Size],
            media_sorts: &[],
            folders_at: None,
            mapped: false,
            covered: false,
        }
    }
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
    /// There are groups, each to be selected as a whole.
    pub groups: bool,
    /// How many items that were selected before can be again.
    pub can_reselect: Option<usize>,
}

/// How the window's panes are laid out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Panes {
    /// Dual-pane view is on.
    pub dual: bool,
    /// Several panes are showing.
    pub split: bool,
    /// The tab whose folders they are, a group's, while that isn't pinned.
    pub group: Option<TabId>,
    /// Some panes have more room than they need have.
    pub uneven: bool,
}

/// Where the preview pane is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preview {
    /// It is hidden.
    #[default]
    Hidden,
    /// In one of its two places.
    At(PreviewPlace),
    /// Beside the files, and with no other place to go to.
    Kept,
}

/// How the sidebar is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sidebar {
    /// Whole at any time.
    #[default]
    Expanded,
    /// A strip of icons that opens on hover.
    Collapsed,
}

/// The settings that change what is offered.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// Hidden items are shown.
    pub show_hidden: bool,
    /// Where the preview pane is.
    pub preview: Preview,
    /// How the sidebar is.
    pub sidebar: Sidebar,
    /// The dark theme is showing.
    pub dark: bool,
    /// Whether Glint's wallpaper is on; none while no picture is chosen for it.
    pub wallpaper: Option<bool>,
    /// Several wallpapers take turns.
    pub wallpapers: bool,
}

/// The tiles of the tab's grid.
#[derive(Clone, Copy, Debug)]
pub struct Tiles {
    /// How big they are.
    pub size: TileSize,
    /// The sizes a step from that, either way: the same one where there is no such step.
    pub smaller: TileSize,
    /// See `smaller`.
    pub bigger: TileSize,
}

impl Default for Tiles {
    fn default() -> Self {
        Tiles {
            size: TileSize::Medium,
            smaller: TileSize::Small,
            bigger: TileSize::Large,
        }
    }
}

/// A tab that can be gone to from the one in front.
#[derive(Clone, Debug)]
pub struct OtherTab {
    /// Its id.
    pub id: TabId,
    /// What the tab strip calls it.
    pub name: String,
    /// The folder it shows, or the first of several.
    pub place: Location,
    /// It shows that folder and nothing else: not a search's results, nor several folders.
    pub is_folder: bool,
    /// Whether it is open.
    pub is: OtherTabIs,
}

/// Whether a tab is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherTabIs {
    /// The one that the person came from.
    CameFrom,
    /// Another one that is open.
    Open,
    /// One that was closed.
    Closed,
}

/// The state the list is built from, read once when the palette opens.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// The active tab's place.
    pub path: Location,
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
    /// The other tabs, the one used last first, and those that were closed.
    pub other_tabs: Vec<OtherTab>,
    /// The panes.
    pub panes: Panes,
    /// What the tab and the window can go back to.
    pub history: History,
    /// What is selected.
    pub selection: Selection,
    /// The settings that change what is offered.
    pub look: Look,
    /// Pinned folders, in the sidebar's order.
    pub pinned: Vec<Location>,
    /// Pinned files, which open as they do from a list.
    pub pinned_files: Vec<Location>,
    /// Home, Documents… with their paths.
    pub known: Vec<(KnownId, PathBuf)>,
    /// The drives.
    pub drives: Vec<Drive>,
    /// Remote connections.
    pub remotes: Vec<RemoteConnection>,
    /// How often and how lately folders were opened.
    pub visits: Vec<(Location, Visit)>,
    /// The grid's tiles now.
    pub tiles: Tiles,
    /// Now, in Unix milliseconds (for frecency).
    pub now: i64,
    /// The selected items, in the order the rows show them.
    pub chosen_entries: Vec<FileEntry>,
    /// The one selected item, when it is a folder that everything can be taken out of
    /// ([`Explorer::can_take_out`](crate::explorer::Explorer::can_take_out)).
    pub comes_apart: Option<FileEntry>,
    /// The rows of the tab, which words can select.
    pub shown: Shown,
    /// The paths of the selected rows, in their order.
    pub selected: Vec<PathBuf>,
    /// The item the keyboard is on, as text.
    pub focus_path: Option<String>,
    /// The folder open in the other pane, when things can be copied or moved into it.
    pub other_pane: Option<Location>,
    /// What Undo would take back.
    pub undo: Option<UndoWhat>,
    /// The steps before that one which can be taken back by themselves, the newest first.
    pub undo_earlier: Vec<EarlierStep>,
    /// What Redo would do again.
    pub redo: Option<UndoWhat>,
    /// Files or folders are on the clipboard: Paste as link is offered.
    pub files_on_clipboard: bool,
    /// How many items the basket holds.
    pub basket: usize,
    /// The path on the clipboard, when it leads somewhere else than the tab's place.
    pub copied_path: Option<String>,
    /// The two files Ctrl+M compares: path and name, left then right.
    pub pair: Option<((String, String), (String, String))>,
    /// The archive file on disk the tab is in, when the tab is inside an archive (the outer one when archives nest).
    pub archive_outer: Option<PathBuf>,
    /// Files can be added to the archive that the tab is in.
    pub adds_files: bool,
    /// Saved searches.
    pub saved_searches: Vec<SavedSearch>,
    /// Named workspaces: id, name, and whether the window shows that layout now.
    pub workspaces: Vec<(String, String, bool)>,
    /// The editors and terminals found on this PC (read in the background).
    pub openers: Vec<Opener>,
    /// The archive file on disk the tab is at the top of (not an archive inside another), and whether its format
    /// holds one file only: what "Extract all" is offered for.
    pub archive_top: Option<ArchiveTop>,
    /// File Explorer's New menu kinds on this PC: extension with its dot, and name.
    pub new_kinds: Vec<(String, String)>,
    /// The commands the person added to the right-click menus.
    pub custom: Vec<CustomCommand>,
    /// The rows that Settings hide from the menus of what is selected and of the folder.
    pub hidden_rows: Vec<HiddenRow>,
    /// The plugins that can be used.
    pub plugins: Arc<[Plugin]>,
    /// What lies around what their commands would run on.
    pub around: Around,
    /// The window answers a program's dialog.
    pub in_dialog: bool,
}

/// What lies around the selected items and around the folder shown, of the names that some commands of plugins are only for
/// (`crate::plugins::look_around`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Around {
    /// Around all of the selected items.
    pub chosen: HashSet<String>,
    /// Around the folder shown.
    pub folder: HashSet<String>,
}

/// The archive file a tab is at the top of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveTop {
    /// The archive file on disk.
    pub outer: PathBuf,
    /// Its format holds a single file ([`SINGLE_FILE`](glint_model::archives::SINGLE_FILE): gz, xz and the like).
    pub single_file: bool,
}

/// The frecency of each folder visited. Made once per list, because looking through every visit for each folder offered
/// is slow with thousands of them.
struct UsedScores<'a>(HashMap<&'a Location, f64>);

impl<'a> UsedScores<'a> {
    fn new(inputs: &'a Inputs) -> Self {
        let mut scores = HashMap::with_capacity(inputs.visits.len());
        for (path, visit) in &inputs.visits {
            // The first visit of each exact path counts.
            scores.entry(path).or_insert_with(|| frecency(visit, inputs.now));
        }
        UsedScores(scores)
    }

    fn of(&self, place: &Location) -> f64 {
        self.0.get(place).copied().unwrap_or(0.)
    }
}

/// The folders used most, best first.
fn used_folders(inputs: &Inputs, scores: &UsedScores, limit: usize) -> Vec<Location> {
    let mut seen = HashSet::new();
    let mut ranked: Vec<(f64, &Location)> = inputs
        .visits
        .iter()
        .map(|(path, _)| path)
        // A folder counts once, whatever the case of its text.
        .filter(|path| seen.insert(path.text().to_lowercase()))
        .map(|path| (scores.of(path), path))
        .collect();
    // A stable sort, best first.
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.into_iter().take(limit).map(|(_, path)| path.clone()).collect()
}

/// The id of the row of the folder at `place`, which is offered once whatever the case of its text.
fn folder_id(place: &Location) -> String {
    format!("folder:{}", place.text().to_lowercase())
}

/// The rows of the open tabs, and those of the closed ones, over the rows of the `folders`. Tabs that have the same name
/// and folder can't be told apart: the one used last has a row.
fn tab_rows(inputs: &Inputs, folders: &[Command]) -> (Vec<Command>, Vec<Command>) {
    let mut seen = HashSet::new();
    let mut rows = |closed: bool| {
        let tabs = inputs.other_tabs.iter();
        let tabs = tabs.filter(|tab| (tab.is == OtherTabIs::Closed) == closed);
        let tabs = tabs.filter(|tab| seen.insert((closed, &tab.name, folder_id(&tab.place))));
        let row = |tab: &OtherTab| {
            let run = if closed {
                Run::Reopen {
                    id: tab.id,
                    place: tab.place.clone(),
                }
            } else {
                Run::Tab(tab.id)
            };
            // It is called and ranked as the folder is.
            let id = folder_id(&tab.place);
            let folder = folders.iter().find(|folder| folder.id == id);
            let name = folder.filter(|_| tab.is_folder).map(|folder| folder.label.clone());
            let name = name.unwrap_or_else(|| tab.name.clone().into());
            let mut row = Command::new(format!("tab:{}", tab.id.0), name, IconName::Folder, Kind::Folder, run);
            row.detail = (!matches!(tab.place, Location::Place(_))).then(|| tab.place.text().into_owned().into());
            row.weight = folder.map_or(0., |folder| folder.weight);
            row.search_only = tab.is != OtherTabIs::CameFrom;
            row
        };
        tabs.map(row).collect::<Vec<_>>()
    };
    (rows(false), rows(true))
}

/// The pinned files and the folders that can be opened, each once: pinned, known, used, drives, remotes, and those
/// `open` elsewhere.
fn places<'a>(inputs: &Inputs, open: impl Iterator<Item = &'a Location>) -> Vec<Command> {
    let scores = UsedScores::new(inputs);
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Command> = Vec::new();
    let mut add_as = |place: &Location, label: SharedString, icon: IconName, weight: f64, run: Run| {
        let id = folder_id(place);
        if !seen.insert(id.clone()) {
            return;
        }
        let mut command = Command::new(id, label, icon, Kind::Folder, run);
        command.detail = Some(place.text().into_owned().into());
        command.weight = weight + (1. + scores.of(place)).log2();
        out.push(command);
    };
    let folders = inputs.pinned.iter().map(|place| (place, Run::Navigate(place.clone())));
    let files = inputs
        .pinned_files
        .iter()
        .map(|file| (file, Run::Open(file.to_path_buf())));
    for (pin, run) in folders.chain(files) {
        add_as(pin, pin.base_name().into_owned().into(), IconName::Pin, 1.5, run);
    }
    let mut add = |place: &Location, label: SharedString, icon: IconName, weight: f64| {
        add_as(place, label, icon, weight, Run::Navigate(place.clone()));
    };
    for (id, path) in &inputs.known {
        add(
            &Location::from_path(path),
            i18n::translate(id.name()),
            known_icon(*id),
            0.5,
        );
    }
    for place in used_folders(inputs, &scores, USED_FOLDERS) {
        add(&place, place.base_name().into_owned().into(), IconName::Folder, 0.);
    }
    for drive in &inputs.drives {
        add(
            // glint-core names a drive by its text.
            &Location::parse(&drive.path),
            crate::explorer::drive_name(drive).into(),
            drive_icon(drive.kind),
            0.,
        );
    }
    for remote in &inputs.remotes {
        // A Windows share, at its own path, which the connection keeps as text.
        add(
            &Location::parse(&remote.endpoint),
            remote.name.clone().into(),
            IconName::Server,
            0.5,
        );
    }
    for place in open {
        add(place, place.base_name().into_owned().into(), IconName::Folder, 0.);
    }
    out
}

/// The folders on offer: open tabs, places, saved searches, closed tabs.
#[must_use]
pub fn folders(inputs: &Inputs) -> Vec<Command> {
    let mut out = places(inputs, std::iter::empty());
    for saved in &inputs.saved_searches {
        let place = if saved.folder.is_this_pc() {
            t!("every drive").to_string()
        } else {
            saved.folder.text().into_owned()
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
    let (mut all, closed) = tab_rows(inputs, &out);
    // Of rows that match as well, the first in this list is shown first: an open tab stands above its folder's row.
    all.extend(out);
    all.extend(closed);
    all
}

/// The id of the command that asks for the folder that the selection goes to.
pub const SEND_TO_FOLDER: &str = "send-to-folder";

/// What goes to a folder that is chosen by its name.
#[derive(Clone, Debug)]
pub struct Sending {
    /// The items.
    pub paths: Vec<PathBuf>,
    /// What Enter does with them. Ctrl+Enter copies them.
    pub kind: JobKind,
    /// Their [`key_of`]s: with thousands of items, a folder can't be compared with each while the window waits.
    keys: HashSet<OsString>,
    /// One item out of each folder they are in: a folder that takes it isn't the one that they all are in.
    one_of_each: Vec<PathBuf>,
}

/// What `path` is filed under, whatever its case.
fn key_of(path: &Path) -> OsString {
    path.to_str().map_or_else(|| path.into(), |text| path_key(text).into())
}

/// Whether `path`, which [`looks_like_path`], says by itself where it is. `..\` and `c:sub` don't: they would be looked
/// for beside the folder that Glint runs in, which nobody means.
fn is_whole(path: &str) -> bool {
    path.starts_with(['\\', '~', '%']) || path.ends_with(':') || Path::new(path).is_absolute()
}

impl Inputs {
    /// Whether tools and other programs reach what the tab lists by its path: it isn't in an archive, nor on a phone.
    pub(super) fn is_on_disk(&self) -> bool {
        !self.listing.in_archive && !self.path.is_on_device()
    }
}

impl Sending {
    /// What is selected, where it can be taken out of the folder shown.
    #[must_use]
    pub fn of(inputs: &Inputs) -> Option<Sending> {
        let kind = files::goes_elsewhere(inputs, &Place::of(inputs)).filter(|_| !inputs.in_dialog)?;
        let paths = inputs.selected.clone();
        let mut folders = HashSet::new();
        let one_of_each = paths.iter().filter(|path| folders.insert(path.parent()));
        Some(Sending {
            keys: paths.iter().map(|path| key_of(path)).collect(),
            one_of_each: one_of_each.cloned().collect(),
            paths,
            kind,
        })
    }

    /// Whether they can go to `folder`: it is on a disk, one of them isn't there already, and it is neither one of them
    /// nor in one.
    fn can_go_to(&self, folder: &Location) -> bool {
        let is_folder = folder.is_folder_path() && !folder.in_archive_path();
        let folder = folder.to_path_buf();
        let in_one = || folder.ancestors().any(|above| self.keys.contains(&key_of(above)));
        is_folder && !in_one() && self.one_of_each.iter().any(|path| droppable(path, &folder))
    }

    /// The folders they can go to.
    #[must_use]
    pub fn folders(&self, inputs: &Inputs) -> Vec<Command> {
        let tabs = inputs.other_tabs.iter();
        let tabs = tabs.filter(|tab| tab.is_folder && tab.is != OtherTabIs::Closed);
        let open = inputs.other_pane.iter().chain(tabs.map(|tab| &tab.place));
        let mut folders = places(inputs, open);
        folders.retain(|folder| matches!(&folder.run, Run::Navigate(place) if self.can_go_to(place)));
        folders
    }

    /// Those of `folders` that `query` finds, with the path itself first when it is a whole one.
    #[must_use]
    pub fn results(&self, folders: &[Command], query: &str) -> Vec<Command> {
        let mut found = results(folders, query);
        found.retain_mut(|row| match &row.run {
            Run::GoTo(text) => {
                row.label = text.clone().into();
                is_whole(text) && self.can_go_to(&Location::parse(text))
            }
            _ => true,
        });
        found
    }
}

/// [`actions_with`] without labels.
#[cfg(test)]
#[must_use]
pub fn actions(inputs: &Inputs) -> Vec<Command> {
    actions_with(inputs, &[])
}

/// Every command that applies to what the active tab shows (the commands that have an action or a plain change here;
/// see the module notes of [`super`] for what waits for its part). `labels` has the names of the labels in Settings →
/// Files → Labels, in their order (`Label: Red`…).
#[must_use]
pub fn actions_with(inputs: &Inputs, labels: &[String]) -> Vec<Command> {
    let place = Place::of(inputs);
    // The Recycle Bin is a place, not a folder: what's done to folders isn't done to it.
    let (bin, in_folder, writable) = (place.bin, place.in_folder, place.writable());
    let can_grid = lists_files(inputs);
    let mut out: Vec<Command> = Vec::new();
    let mut push = |condition: bool, command: Command| {
        if condition && (!inputs.in_dialog || helps_to_choose(&command.id)) {
            out.push(command);
        }
    };

    let shape = match (can_grid, inputs.view.mode) {
        (false, _) => Shape::ListOnly,
        (true, _) if inputs.view.covered => Shape::Covered,
        (true, ViewMode::List) => Shape::List,
        (true, ViewMode::Grid) => Shape::Grid,
        (true, ViewMode::Photos) => Shape::Photos,
        (true, ViewMode::Columns) => Shape::Columns,
    };
    find_and_view(inputs, &place, shape, &mut push);
    tile_commands(
        inputs,
        can_grid,
        matches!(shape, Shape::Grid | Shape::Photos),
        &mut push,
    );
    toggles_and_navigation(inputs, in_folder, &mut push);
    places_and_windows(inputs, bin, &mut push);
    tab_commands(inputs, &mut push);
    pane_commands(inputs, in_folder, &place, &mut push);
    file_commands(inputs, in_folder, &place, labels, &mut push);
    edit_commands(inputs, &place, &mut push);
    basket_and_properties(inputs, writable, &place, &mut push);
    app_commands(inputs, &mut push);
    for row in &inputs.hidden_rows {
        let command = hidden_row(row, out.len());
        if !out.iter().any(|listed| does_the_same(listed, &command)) {
            out.push(command);
        }
    }
    out
}

/// What a row does that Settings hide from its menu, as the `nth` command. It is there once something is typed.
fn hidden_row(row: &HiddenRow, nth: usize) -> Command {
    let english = row.english.as_ref().filter(|_| i18n::language() == Language::En);
    let label = english.unwrap_or(&row.label).clone();
    let id = format!("hidden-row-{nth}");
    let mut command = Command::new(id, label, row.icon, Kind::Action, Run::Row(row.run.clone()));
    command.shortcut.clone_from(&row.hint);
    command.search_only = true;
    command
}

/// Whether `listed` is `row`, a hidden one of a menu, under a name of its own.
fn does_the_same(listed: &Command, row: &Command) -> bool {
    if listed.label == row.label {
        return true;
    }
    match (&listed.run, &row.run) {
        (Run::Menu(event), Run::Row(menus::Run::Ask(asked))) => event == asked,
        (Run::Action(make), Run::Row(menus::Run::Command(command))) => make().partial_eq(&*command.action()),
        _ => false,
    }
}

/// The commands that help to find files and to choose among them. A window that answers a program's dialog has no others:
/// they take a tab, a pane or a window of their own, or change what Glint's own window keeps.
pub(super) const FOR_CHOOSING: [&str; 29] = [
    "get-access",
    "find",
    "view-list",
    "view-grid",
    "view-photos",
    "zoom-in",
    "zoom-out",
    "quick-look",
    "hidden",
    "flat-view",
    "preview",
    "refresh",
    "back",
    "forward",
    "up",
    "hop",
    "go-to-copied",
    "this-pc",
    "recent",
    "gallery",
    "copy-path",
    "new-folder",
    "undo",
    "redo",
    "properties",
    "select-all",
    "reselect",
    "select-newest",
    "invert-selection",
];
/// What the ids of more of them begin with.
const SETS_FOR_CHOOSING: [&str; 3] = ["sort-", "group-", "tiles-"];

fn helps_to_choose(id: &str) -> bool {
    FOR_CHOOSING.contains(&id) || SETS_FOR_CHOOSING.iter().any(|set| id.starts_with(set))
}

/// [`all_with`] without labels.
#[cfg(test)]
#[must_use]
pub fn all(inputs: &Inputs) -> Vec<Command> {
    all_with(inputs, &[])
}

/// Everything the palette offers: the folders, then the commands. `labels` has the labels' names (see
/// [`actions_with`]). In another language than English, each name the language changes keeps its English too
/// ([`Command::english`]): people type the names the README, tutorials and English Glint use.
#[must_use]
pub fn all_with(inputs: &Inputs, labels: &[String]) -> Vec<Command> {
    let listed = || {
        let mut commands = folders(inputs);
        commands.extend(actions_with(inputs, labels));
        commands
    };
    let mut commands = listed();
    if i18n::language() == Language::En {
        return commands;
    }
    // The same list made again in English: the same inputs make the same commands in the same order.
    let english = glint_model::i18n::speaking(Language::En, listed);
    for (command, english) in commands.iter_mut().zip(english) {
        if command.id == english.id && command.label != english.label {
            command.english = Some(english.label);
        }
    }
    commands
}

/// `text` without the quotes that File Explorer's "Copy as path" puts round a path.
fn unquoted(text: &str) -> &str {
    trim(text).trim_matches('"')
}

/// Typed text that's a location rather than a search: `C:\…`, `\\server`, `~`, `%APPDATA%`, `.\…`, in quotes or not.
#[must_use]
pub fn looks_like_path(text: &str) -> bool {
    let text = unquoted(text);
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
/// Nothing typed: the folders used most, with the tab the person came from after the first, then every command.
/// Otherwise a match in the label counts more than one only in a folder's path, where the letters typed must be close
/// together (in a long path they'd turn up anywhere). A match in the English name counts as one in the label, a little
/// less (`name_score`): each command is listed once, for the better of its two names.
///
/// Once one of them has what is typed as it is, the others are listed only where it could be meant ([`is_meant`]).
#[must_use]
pub fn rank(commands: &[Command], query: &str) -> Vec<Command> {
    let q = trim(query);
    if q.is_empty() {
        let of = |kind: Kind| commands.iter().filter(move |c| c.kind == kind && !c.search_only);
        let (came_from, mut folders): (Vec<_>, Vec<_>) = of(Kind::Folder).partition(|c| matches!(c.run, Run::Tab(_)));
        folders.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        // A list of nothing but folders has all of them.
        if of(Kind::Action).next().is_some() {
            folders.truncate(FOLDERS_WHEN_EMPTY);
        }
        let second = folders.len().min(1);
        folders.splice(second..second, came_from);
        // Then the actions, in the order they were declared.
        return folders.into_iter().chain(of(Kind::Action)).cloned().collect();
    }
    let mut scored: Vec<(f64, &Command)> = commands
        .iter()
        .filter_map(|c| {
            let by_name = name_score(c, q).map(|(score, _)| score);
            let by_detail = c.detail.as_ref().and_then(|d| fuzzy_score(q, d, true));
            let score = match (by_name, by_detail) {
                (Some(name), _) => name + 2.,
                (None, Some(detail)) => detail - 1.,
                (None, None) => return None,
            };
            Some((score + c.weight, c))
        })
        .collect();
    if scored.iter().any(|(_, command)| in_one_piece(command, q)) {
        scored.retain(|(_, command)| texts(command).any(|text| is_meant(q, text)));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().take(MOST_MATCHES).map(|(_, c)| c.clone()).collect()
}

/// What a command is found by: its name, its English name, and a folder's path.
fn texts(command: &Command) -> impl Iterator<Item = &SharedString> {
    [Some(&command.label), command.english.as_ref(), command.detail.as_ref()]
        .into_iter()
        .flatten()
}

/// Whether one of the command's texts has `q` as it is.
fn in_one_piece(command: &Command, q: &str) -> bool {
    let q = fold(q);
    texts(command).any(|text| fold(text).contains(&q))
}

/// The one of `readings` to list the matches of: the first that a command has in one piece, or else the first with any
/// match. The Arabic text for "light" could be "libt" too, whose letters are somewhere in many a long name.
#[must_use]
pub fn best_reading(commands: &[Command], readings: &[String]) -> Option<String> {
    let in_one = |read: &&String| commands.iter().any(|command| in_one_piece(command, read));
    let matches = |read: &&String| !rank(commands, read).is_empty();
    let best = readings.iter().find(in_one);
    best.or_else(|| readings.iter().find(matches)).cloned()
}

/// How much less a match in a command's English name counts than the same match in the name shown: a tie goes to
/// the name on screen.
const ENGLISH_BEHIND: f64 = 1.0;

/// How well `q` matches a command's name: as shown, or in English ([`Command::english`]), whichever is better;
/// and whether that was the English. `None` when neither matches.
fn name_score(command: &Command, q: &str) -> Option<(f64, bool)> {
    let shown = fuzzy_score(q, &command.label, false);
    let english = command
        .english
        .as_ref()
        .and_then(|english| fuzzy_score(q, english, false))
        .map(|score| score - ENGLISH_BEHIND);
    match (shown, english) {
        (Some(shown), Some(english)) if english > shown => Some((english, true)),
        (Some(shown), _) => Some((shown, false)),
        (None, english) => english.map(|english| (english, true)),
    }
}

/// The command's English name when `query` found it by that rather than by the name shown ("dual" finds
/// 双窗格：两个文件夹并排 by "Dual pane: two folders side by side"). The list shows it after the label: why the
/// command is there.
#[must_use]
pub fn found_by_english<'a>(command: &'a Command, query: &str) -> Option<&'a SharedString> {
    let q = trim(query);
    if q.is_empty() {
        return None;
    }
    name_score(command, q)
        .filter(|(_, english)| *english)
        .and(command.english.as_ref())
}

/// The "Go to `<text>`" row for typed text that looks like a path.
#[must_use]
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
#[must_use]
pub fn results(commands: &[Command], query: &str) -> Vec<Command> {
    let q = trim(query);
    let found = rank(commands, q);
    if !looks_like_path(q) {
        return found;
    }
    std::iter::once(go_row(unquoted(q))).chain(found).collect()
}

/// `results` with the settings that Settings' own search finds for `query`, less those that a command is named as. They
/// come after the last command that could be meant, and before those that only have the letters of the text somewhere.
/// One with a word that begins as the text does ("Schriftart") comes before the commands that have it inside a word
/// ("Überschriften"), but after those whose words begin with its letters.
#[must_use]
pub fn with_settings(mut results: Vec<Command>, query: &str) -> Vec<Command> {
    let q = trim(query);
    let mut settings: Vec<Command> = pages::find(q).into_iter().map(setting_row).collect();
    let is_command = |name: &SharedString| results.iter().any(|c| c.kind == Kind::Action && c.label == *name);
    settings.retain(|setting| !is_command(&setting.label));
    settings.truncate(MOST_SETTINGS);
    let words: Vec<String> = pages::words(q).collect();
    let has_words = |command: &Command| {
        let has_word = |text: &SharedString, word: &String| pages::has_word(text, word) || begins_word(word, text);
        let has_all = |text: &SharedString| words.iter().all(|word| has_word(text, word));
        matches!(command.run, Run::Select { .. }) || texts(command).any(has_all)
    };
    let could_be_meant = |command: &Command| has_words(command) || texts(command).any(|text| is_meant(q, text));
    let is_named = |command: &Command| has_words(command) || texts(command).any(|text| are_initials(q, text));
    let (named, others): (Vec<_>, Vec<_>) = settings.into_iter().partition(has_words);
    let after = |last: Option<usize>| last.map_or(0, |last| last + 1);
    let at = after(results.iter().rposition(could_be_meant));
    results.splice(at..at, others);
    let at = after(results.iter().take(at).rposition(is_named));
    results.splice(at..at, named);
    results
}

/// The row of a setting, with the page it is on.
fn setting_row(entry: &'static pages::Entry) -> Command {
    let label = i18n::translate(entry.label);
    let id = format!("setting:{}:{}", entry.page.slot(), entry.label);
    let mut row = Command::new(id, label, IconName::Settings, Kind::Action, Run::Setting(entry));
    row.english = (row.label != entry.label).then(|| entry.label.into());
    row.detail = Some(i18n::join(&[t!("Settings"), entry.page.name()], i18n::Separator::Dot).into());
    row
}

/// The byte ranges of `text` that `query` matched, merged where letters touch: what to highlight. Empty when
/// nothing is typed or nothing matches. `tight` is for a folder's path.
#[must_use]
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
