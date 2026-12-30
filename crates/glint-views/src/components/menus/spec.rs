//! What a menu holds, as plain data, and what each item does when chosen.
//!
//! A menu is built as a [`Vec<Node>`] by [`item`](super::item) and [`folder`](super::folder), and drawn by
//! [`view`](super::view). Keeping it data makes the menus testable without a window: the tests read the labels,
//! their order, the separators and the conditions off the spec, and only the keyboard and mirroring tests need
//! a window.
//!
//! [`visible_items`] is what a menu shows once the hidden items are gone, with no heading over nothing, no empty strip
//! or submenu, and no leading, trailing or doubled separator.

use super::event::MenuEvent;
use crate::actions;
use crate::components::file_grid::label_read;
use crate::components::keyed::keys_of;
use crate::kit::prelude::*;
use crate::{i18n, state, t};
use glint_core::newmenu::NewKind;
use glint_core::shellmenu::Subject;
use glint_model::location::Location;
use glint_model::mosaic::Arrangement;
use std::any::Any;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One thing in a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A row.
    Item(Entry),
    /// A menu of its own: choosing it (or the arrow toward the end of the line) shows `items` in the menu's
    /// place, with a Back row.
    Menu {
        label: SharedString,
        icon: Option<Glyph>,
        disabled: bool,
        items: Vec<Node>,
    },
    /// Starts a section, with a line above it unless it's first; it goes when nothing is under it.
    Heading(SharedString),
    /// A line between sections.
    Separator,
    /// A compact top strip of icon buttons for the frequent commands (Cut, Copy, Paste, Rename, Copy path, Pin,
    /// Delete).
    Strip(Vec<Entry>),
    /// The card a menu starts with: what it is for, as a picture, a name, a line of facts and badges.
    /// Never a stop for the keyboard; its height doesn't change while the menu
    /// is open.
    Head(Head),
    /// The labels' dots, one press labels: a row right under the strip.
    Swatches(Vec<Entry>),
}

impl Node {
    /// A submenu.
    #[must_use]
    pub fn menu(label: SharedString, icon: impl Into<Glyph>, items: Vec<Option<Node>>) -> Node {
        Node::Menu {
            label,
            icon: Some(icon.into()),
            disabled: false,
            items: items.into_iter().flatten().collect(),
        }
    }

    /// The rows of a menu that are wanted least, under More. One that is alone there stands in its place.
    #[must_use]
    pub fn more(items: Vec<Option<Node>>) -> Option<Node> {
        let mut items = visible_items(items.into_iter().flatten().collect());
        if items.len() == 1 {
            return items.pop();
        }
        let items = items.into_iter().map(Some).collect();
        Some(Node::menu(t!("More"), IconName::Ellipsis, items))
    }
}

/// What stands before the name of a submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// One of Glint's icons.
    Icon(IconName),
    /// The icon of the plugin with this id, which the rows are of.
    Plugin(SharedString),
}

impl From<IconName> for Glyph {
    fn from(icon: IconName) -> Self {
        Self::Icon(icon)
    }
}

/// The card a menu starts with.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// The item's name, the folder's, or "3 items".
    pub title: SharedString,
    pub picture: HeadPicture,
    /// What is known, most telling first: "PNG image", "2.4 MB", "1920 × 1080". The view draws as many as it has room
    /// for, in a line.
    pub facts: Vec<String>,
    /// What is worth pointing out, most important first (the view draws three at most).
    pub badges: Vec<Badge>,
    /// "Changed yesterday": ends the line of facts when there is room.
    pub changed: Option<SharedString>,
}

impl Head {
    /// The facts in a line, all of them: "PNG image · 2.4 MB · 1920 × 1080".
    #[must_use]
    pub fn line(&self) -> SharedString {
        i18n::join(&self.facts, i18n::Separator::Dot).into()
    }

    /// The head with its folder, the one at `path`, as the rows draw it.
    #[must_use]
    pub(super) fn of_folder_at(mut self, path: &Path, cx: &App) -> Self {
        if let HeadPicture::Folder { place, label } = &mut self.picture {
            *place = Some(Location::from_path(path));
            *label = label_read(path, cx);
        }
        self
    }
}

/// The picture in a menu's head.
#[derive(Clone, Debug, PartialEq)]
pub enum HeadPicture {
    /// The file that is called as the head's title says.
    File,
    /// A folder.
    Folder {
        /// Where it is, once that is known: it can have an icon of its own.
        place: Option<Location>,
        /// The color of its label, if it has one.
        label: Option<Hsla>,
    },
    /// Several items.
    Several,
}

impl HeadPicture {
    /// A folder of which no more is known.
    pub const FOLDER: Self = Self::Folder {
        place: None,
        label: None,
    };
}

/// One thing worth pointing out in a menu's head: "In use by Word", "From github.com".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    pub label: SharedString,
    pub icon: IconName,
    pub tone: Tone,
    /// Its tooltip.
    pub tip: Option<SharedString>,
    /// What pressing it does ([`Run::Nothing`]: it only says).
    pub run: Run,
}

/// How a badge is colored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Something to know.
    Plain,
    /// Something to mind.
    Warn,
    /// Something reassuring.
    Good,
}

/// A row, or one button of the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The words, already translated.
    pub label: SharedString,
    /// All of the words, when the label has a name in it that was shortened to keep the menu narrow.
    pub whole: Option<SharedString>,
    /// Its picture; none for a row that is only a check mark.
    pub icon: Option<IconName>,
    /// A picture of its own (an app's icon, as File Explorer shows it) drawn in the icon's place: the New menu's kinds
    /// of file. `icon` stays as what a row falls back to.
    pub picture: Option<Arc<RenderImage>>,
    /// The key it has elsewhere, as text ("Ctrl+C").
    pub hint: Option<SharedString>,
    /// Greyed out and not chosen.
    pub disabled: bool,
    /// In the warning color (Delete).
    pub danger: bool,
    /// In the accent color (a pinned folder's pin).
    pub active: bool,
    /// `Some` makes it one of a set or an on/off row: a check mark in place of the icon, checked or not.
    pub check: Option<bool>,
    /// What choosing it does.
    pub run: Run,
    /// Why it is greyed out, for its tooltip and for screen readers.
    pub why_not: Option<SharedString>,
    /// A color of its own (`0xRRGGBB`), drawn as a dot: a label's in [`Node::Swatches`], where none is the hollow ring of
    /// "No label", or a row's, in its icon's place.
    pub tone: Option<u32>,
    /// How deep it is under the rows before it, from 0, in a menu that is an outline: it is indented by that.
    pub level: Option<usize>,
    /// A way to lay so many panes out, drawn in small in the icon's place.
    pub arranged: Option<(Arrangement, usize)>,
}

impl Entry {
    /// A row that does `run`.
    #[must_use]
    pub fn new(label: SharedString, icon: IconName, run: Run) -> Entry {
        Entry {
            label,
            whole: None,
            icon: Some(icon),
            picture: None,
            hint: None,
            disabled: false,
            danger: false,
            active: false,
            check: None,
            run,
            why_not: None,
            tone: None,
            level: None,
            arranged: None,
        }
    }

    /// A row that dispatches a workspace command; its key is the command's.
    #[must_use]
    pub fn command(label: SharedString, icon: IconName, command: Command) -> Entry {
        let mut entry = Entry::new(label, icon, Run::Command(command));
        entry.hint = command.hint();
        entry
    }

    /// A row handled here.
    #[must_use]
    pub fn task(label: SharedString, icon: IconName, task: Task) -> Entry {
        Entry::new(label, icon, Run::Do(task))
    }

    /// A row the window answers, by a [`MenuEvent`].
    #[must_use]
    pub fn ask(label: SharedString, icon: IconName, event: MenuEvent) -> Entry {
        Entry::new(label, icon, Run::Ask(event))
    }

    /// A row that hands `choice` back to the part that showed the menu ([`Run::pick`]).
    #[must_use]
    pub fn pick(label: SharedString, icon: IconName, choice: impl Choice) -> Entry {
        Entry::new(label, icon, Run::pick(choice))
    }

    /// A line of grey explanation that can't be chosen ("Read-only: inside an archive").
    #[must_use]
    pub fn note(label: SharedString, icon: IconName) -> Entry {
        let mut entry = Entry::new(label, icon, Run::Nothing);
        entry.disabled = true;
        entry
    }

    /// Says that `words` are all of the words, for a label with a name in it that may have been shortened.
    #[must_use]
    pub fn in_full(mut self, words: SharedString) -> Entry {
        self.whole = (words != self.label).then_some(words);
        self
    }

    /// All of the words: what a screen reader and a tooltip say, and what typing looks in.
    #[must_use]
    pub fn words(&self) -> &SharedString {
        self.whole.as_ref().unwrap_or(&self.label)
    }

    /// Draws `pixels` (an app's icon, as File Explorer shows it) in the icon's place. None, or pixels that don't
    /// make a picture, leave the row with its icon.
    #[must_use]
    pub fn with_picture(mut self, pixels: Option<&glint_core::thumbs::Pixels>) -> Entry {
        self.picture = pixels.and_then(crate::core_bridge::picture);
        self
    }

    /// Shows `text` as the key: one that is the view's own, and no command's.
    #[must_use]
    pub fn hinted(mut self, text: &'static str) -> Entry {
        self.hint = Some(text.into());
        self
    }

    /// Shows the key `command` has, for a row that does the same thing by other means.
    #[must_use]
    pub fn hint_of(self, command: Command) -> Entry {
        self.key_of(&*command.action())
    }

    /// Shows the key that runs `action`, for a row that does the same thing by other means and is none of [`Command`]'s.
    #[must_use]
    pub fn key_of(mut self, action: &dyn Action) -> Entry {
        self.hint = keys_of(action);
        self
    }

    /// Greyed out when `yes`.
    #[must_use]
    pub fn disabled(mut self, yes: bool) -> Entry {
        self.disabled = yes;
        self
    }

    /// Greyed out when `yes`, and saying `why` (its tooltip, and what a screen reader adds).
    #[must_use]
    pub fn disabled_because(mut self, yes: bool, why: Option<&SharedString>) -> Entry {
        self.disabled = yes;
        self.why_not = if yes { why.cloned() } else { None };
        self
    }

    /// In the warning color when `yes`.
    #[must_use]
    pub fn danger(mut self, yes: bool) -> Entry {
        self.danger = yes;
        self
    }

    /// In the accent color when `yes`.
    #[must_use]
    pub fn active(mut self, yes: bool) -> Entry {
        self.active = yes;
        self
    }

    /// An on/off row, on when `yes`.
    #[must_use]
    pub fn checked(mut self, yes: bool) -> Entry {
        self.check = Some(yes);
        self
    }

    /// `level` deep in an outline, from 0.
    #[must_use]
    pub fn at_level(mut self, level: usize) -> Entry {
        self.level = Some(level);
        self
    }

    /// Drawn with `panes` panes laid out as `how` says.
    #[must_use]
    pub fn arranged(mut self, how: Arrangement, panes: usize) -> Entry {
        self.arranged = Some((how, panes));
        self
    }

    /// Drawn with a dot of this color (`0xRRGGBB`).
    #[must_use]
    pub fn toned(mut self, color: u32) -> Entry {
        self.tone = Some(color);
        self
    }

    /// What Windows' own menu is for, when that is what this row opens: it hangs beside the row as a flyout does.
    #[must_use]
    pub fn windows_menu(&self) -> Option<&Subject> {
        match &self.run {
            Run::Do(Task::WindowsMenu(subject)) => Some(subject),
            _ => None,
        }
    }

    /// As a node.
    #[must_use]
    pub fn node(self) -> Node {
        Node::Item(self)
    }
}

/// `Some(node)` when `condition`, for an item a menu has only sometimes.
pub(super) fn when(condition: bool, node: impl FnOnce() -> Node) -> Option<Node> {
    condition.then(node)
}

/// A line between sections, for a menu's array.
pub(super) fn separator() -> Node {
    Node::Separator
}

/// What choosing an item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// Dispatches a workspace command on what had the keyboard when the menu opened, so the workspace's own
    /// handlers do it (and its undo, its copy queue, its confirmations).
    Command(Command),
    /// Done here, with the explorer and the app's services.
    Do(Task),
    /// Told to the window as a [`MenuEvent`], for the part that does it.
    Ask(MenuEvent),
    /// A choice the part that showed the menu reads back itself, as a value of its own type ([`Run::picked`]).
    /// Nothing anywhere else acts on it.
    Pick(Picked),
    /// Turned on or off by the menu itself, which stays open.
    Toggle(Switch),
    /// Nothing: a note.
    Nothing,
}

/// A setting that a menu's row turns on and off, for what the rows beside it do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    /// What is compressed or dropped on an archive goes to the Recycle Bin once the archive holds it.
    DeletesOriginals,
    /// A new archive is made in the other pane's folder.
    InOtherPane,
}

impl Switch {
    /// Turns the setting on if it is off, or off if it is on, and gives what it is then.
    pub(super) fn flip(self, cx: &mut App) -> bool {
        let mut on = false;
        state::update(cx, |settings| {
            let setting = match self {
                Switch::DeletesOriginals => &mut settings.archives.deletes_originals,
                Switch::InOtherPane => &mut settings.archives.in_other_pane,
            };
            *setting = !*setting;
            on = *setting;
        });
        on
    }
}

impl Run {
    /// The run of a row that hands `choice` back to the part that showed the menu.
    #[must_use]
    pub fn pick(choice: impl Choice) -> Run {
        Run::Pick(Picked(Arc::new(choice)))
    }

    /// The choice this run hands back, when it is a `T`. Another part's choice, or any other run, is `None`.
    #[must_use]
    pub fn picked<T: Choice>(&self) -> Option<&T> {
        let Run::Pick(Picked(choice)) = self else {
            return None;
        };
        (&**choice as &dyn Any).downcast_ref()
    }
}

/// What a row of a menu asks of the part that showed it, as that part's own type (the tab strip's `TabAction`, the
/// command bar's `Pick`). Every `Debug + Eq + Send + Sync` type is one.
pub trait Choice: Any + Debug + Send + Sync {
    /// Whether `other` is the same choice: a value of the same type, equal to this one.
    fn same(&self, other: &dyn Choice) -> bool;
}

impl<T: Any + Debug + Eq + Send + Sync> Choice for T {
    fn same(&self, other: &dyn Choice) -> bool {
        (other as &dyn Any).downcast_ref::<T>() == Some(self)
    }
}

/// A [`Choice`] as a [`Run::Pick`] carries it: made by [`Run::pick`], read by [`Run::picked`].
#[derive(Clone, Debug)]
pub struct Picked(Arc<dyn Choice>);

impl PartialEq for Picked {
    fn eq(&self, other: &Picked) -> bool {
        self.0.same(&*other.0)
    }
}

impl Eq for Picked {}

/// The workspace commands the menus dispatch: each is one of [`mod@crate::actions`]'s unit actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    OpenInNewTab,
    QuickLook,
    Rename,
    BatchRename,
    Cut,
    Copy,
    Paste,
    CopyPath,
    Delete,
    Undo,
    Redo,
    SelectAll,
    Reselect,
    Refresh,
    NewFolder,
    Properties,
    CompareFiles,
    SendToFolder,
    ListView,
    GridView,
    PhotosView,
    ColumnsView,
    ToggleHidden,
    TogglePreview,
    DiskUsage,
    GridLarger,
    GridSmaller,
}

impl Command {
    /// The action to dispatch.
    #[must_use]
    pub fn action(self) -> Box<dyn Action> {
        match self {
            Command::Open => Box::new(actions::OpenItem),
            Command::OpenInNewTab => Box::new(actions::OpenInNewTab),
            Command::QuickLook => Box::new(actions::QuickLook),
            Command::Rename => Box::new(actions::Rename),
            Command::BatchRename => Box::new(actions::BatchRename),
            Command::Cut => Box::new(actions::Cut),
            Command::Copy => Box::new(actions::Copy),
            Command::Paste => Box::new(actions::Paste),
            Command::CopyPath => Box::new(actions::CopyPath),
            Command::Delete => Box::new(actions::Delete),
            Command::Undo => Box::new(actions::Undo),
            Command::Redo => Box::new(actions::Redo),
            Command::SelectAll => Box::new(actions::SelectAll),
            Command::Reselect => Box::new(actions::Reselect),
            Command::Refresh => Box::new(actions::Refresh),
            Command::NewFolder => Box::new(actions::NewFolder),
            Command::Properties => Box::new(actions::Properties),
            Command::CompareFiles => Box::new(actions::CompareFiles),
            Command::SendToFolder => Box::new(actions::SendToFolder),
            Command::ListView => Box::new(actions::ListView),
            Command::GridView => Box::new(actions::GridView),
            Command::PhotosView => Box::new(actions::PhotosView),
            Command::ColumnsView => Box::new(actions::ColumnsView),
            Command::ToggleHidden => Box::new(actions::ToggleHidden),
            Command::TogglePreview => Box::new(actions::TogglePreview),
            Command::DiskUsage => Box::new(actions::DiskUsage),
            Command::GridLarger => Box::new(actions::GridLarger),
            Command::GridSmaller => Box::new(actions::GridSmaller),
        }
    }

    /// The key that runs it, as the menus show it. None for a command with no key.
    #[must_use]
    pub fn hint(self) -> Option<SharedString> {
        keys_of(&*self.action())
    }
}

/// What Glint does itself, with the explorer and the app's services, when an item is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    /// Opens a folder (or an archive) in the active tab (`navigate`).
    Navigate(Location),
    /// Opens each in a new tab.
    OpenInNewTabs(Vec<Location>),
    /// Opens a folder in the other pane than the one the menu is for, of those on screen.
    OpenInOtherPane { path: Location, from: usize },
    /// Tiles the folders beside the pane the menu is for, in the same tab.
    OpenSideBySide { paths: Vec<Location>, from: usize },
    /// Puts text on the clipboard and says "Copied path" or "Copied paths".
    CopyText { text: String, paths: usize },
    /// Pins a folder to the sidebar, or unpins it.
    TogglePin(Location),
    /// Pins what is selected to the sidebar, folders and files, or unpins all of it.
    PinItems {
        items: Vec<(Location, glint_model::store::PinKind)>,
        pin: bool,
    },
    /// Asks what a pinned place is called in the sidebar ("Rename in sidebar…"), and keeps it.
    NamePin(Location),
    /// Puts a pinned place where another one is in the sidebar ("Move up in sidebar", "Move down in sidebar").
    MovePin { place: Location, target: Location },
    /// Puts a pinned place in another section of the sidebar ("Move to Quick access", "Move to Pinned").
    PutPin {
        place: Location,
        section: glint_model::sidebar::SidebarSection,
    },
    /// Hides a place Glint put in the sidebar ("Hide from sidebar"), with Undo.
    HideInSidebar(glint_model::sidebar::SidebarPart),
    /// Reads the drives again: This PC's Refresh.
    RefreshDrives,
    /// Makes a USB drive or a disc safe to take out.
    Eject { drive: Location, name: SharedString },
    /// Windows' "Continue": asks for access to a folder that is closed.
    GetAccess(Option<crate::explorer::TabId>),
    /// "Show more options": Windows' own menu for this, at the point the menu opened.
    WindowsMenu(Subject),
    /// Makes a file of this kind in the folder shown, chosen in Windows' own menu.
    NewFile(NewKind),
    /// A terminal in a folder.
    OpenTerminal(Location),
    /// Windows' "Open with" picker.
    OpenWith(PathBuf),
    /// Runs a program or script as administrator.
    RunAsAdmin(PathBuf),
    /// Windows' Properties window.
    ShowProperties(PathBuf),
    /// Opens a file or folder in an editor or terminal found on this PC: its id, its name for the message when it
    /// fails, and the path.
    OpenIn {
        opener: String,
        name: String,
        path: PathBuf,
    },
    /// File Explorer's own window on a folder.
    OpenInFileExplorer(Location),
    /// Opens the folder an archive was extracted to, in the active tab: as [`Task::Navigate`], and a row of its
    /// own for Suggested to put forward.
    OpenExtracted(Location),
    /// Sorts the list by this column, the way a click on its header does: the biggest, longest or newest first
    /// where that is wanted. Nothing when it already is.
    SortBy(glint_model::entries::SortKey),
    /// Turns the list's order round to this one, keeping the column.
    SortOrder { desc: bool },
    /// Puts the list's folders before its files, after them or among them.
    FoldersAt(glint_model::entries::FoldersAt),
    /// Groups the list (Group by).
    GroupBy(glint_model::groups::GroupBy),
    /// Shows the grid with tiles of this size.
    TileSize(glint_model::grid::TileSize),
}

/// The items a menu shows. Strips left with no button, submenus left with nothing, headings with nothing under them,
/// and separators that lead, trail, double up, follow a strip or precede a heading are dropped. Submenus are cleaned
/// the same way.
#[must_use]
pub fn visible_items(items: Vec<Node>) -> Vec<Node> {
    let kept: Vec<Node> = items
        .into_iter()
        .filter_map(|node| match node {
            Node::Strip(entries) | Node::Swatches(entries) if entries.is_empty() => None,
            Node::Menu {
                label,
                icon,
                disabled,
                items,
            } => {
                let items = visible_items(items);
                (!items.is_empty()).then_some(Node::Menu {
                    label,
                    icon,
                    disabled,
                    items,
                })
            }
            node => Some(node),
        })
        .collect();
    // A heading needs a real item under it. The items are moved, here and below: a row can hold the path of every
    // item selected, and a copy of the rows is a copy of all of them.
    let mut headed: Vec<Node> = Vec::with_capacity(kept.len());
    let mut rest = kept.into_iter().peekable();
    while let Some(node) = rest.next() {
        let item_under = rest
            .peek()
            .is_some_and(|next| !matches!(next, Node::Separator | Node::Heading(_)));
        if !matches!(node, Node::Heading(_)) || item_under {
            headed.push(node);
        }
    }
    // A line only between two items: not first, not after another line, a strip or the head, not before a heading,
    // and not last (lines left at the end by items that were dropped all go).
    let mut lined: Vec<Node> = Vec::with_capacity(headed.len());
    let mut rest = headed.into_iter().peekable();
    while let Some(node) = rest.next() {
        if matches!(node, Node::Separator)
            && (lined
                .last()
                .is_none_or(|before| matches!(before, Node::Separator | Node::Strip(_) | Node::Head(_)))
                || matches!(rest.peek(), Some(Node::Heading(_))))
        {
            continue;
        }
        lined.push(node);
    }
    while matches!(lined.last(), Some(Node::Separator)) {
        lined.pop();
    }
    lined
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icons_pixels_give_the_row_its_own_picture_and_nothing_keeps_the_icon() {
        let row = |pixels: Option<&glint_core::thumbs::Pixels>| {
            Entry::task("Word".into(), IconName::FilePlus, Task::RefreshDrives).with_picture(pixels)
        };
        let icon = glint_core::thumbs::Pixels {
            width: 2,
            height: 1,
            bgra: vec![1, 2, 3, 255, 4, 5, 6, 128],
        };
        let with = row(Some(&icon));
        let picture = with.picture.as_ref().expect("a picture");
        assert_eq!(picture.as_bytes(0), Some(&icon.bgra[..]));
        // The icon stays as what the row falls back to.
        assert_eq!(with.icon, Some(IconName::FilePlus));
        assert!(row(None).picture.is_none());
        let short = glint_core::thumbs::Pixels {
            width: 2,
            height: 2,
            bgra: vec![0; 4],
        };
        assert!(row(Some(&short)).picture.is_none());
    }

    fn item(label: &str) -> Node {
        Entry::task(label.to_string().into(), IconName::File, Task::RefreshDrives).node()
    }

    fn labels(items: &[Node]) -> Vec<String> {
        items
            .iter()
            .map(|node| match node {
                Node::Item(e) => e.label.to_string(),
                Node::Menu { label, .. } => format!("{label}>"),
                Node::Heading(h) => format!("# {h}"),
                Node::Separator => "-".into(),
                Node::Strip(entries) => format!("[{}]", entries.len()),
                Node::Head(head) => format!("<{}>", head.title),
                Node::Swatches(entries) => format!("({})", entries.len()),
            })
            .collect()
    }

    #[test]
    fn a_commands_hint_is_the_key_the_bindings_table_gives_it() {
        assert_eq!(Command::Copy.hint().as_deref(), Some("Ctrl+C"));
        assert_eq!(Command::Cut.hint().as_deref(), Some("Ctrl+X"));
        assert_eq!(Command::Paste.hint().as_deref(), Some("Ctrl+V"));
        assert_eq!(Command::Delete.hint().as_deref(), Some("Del"));
        assert_eq!(Command::Rename.hint().as_deref(), Some("F2"));
        assert_eq!(Command::Open.hint().as_deref(), Some("Enter"));
        assert_eq!(Command::OpenInNewTab.hint().as_deref(), Some("Ctrl+Enter"));
        assert_eq!(Command::QuickLook.hint().as_deref(), Some("Space"));
        assert_eq!(Command::CopyPath.hint().as_deref(), Some("Ctrl+Shift+C"));
        assert_eq!(Command::Properties.hint().as_deref(), Some("Alt+Enter"));
        assert_eq!(Command::NewFolder.hint().as_deref(), Some("Ctrl+Shift+N"));
        assert_eq!(Command::Refresh.hint().as_deref(), Some("F5"));
        assert_eq!(Command::Undo.hint().as_deref(), Some("Ctrl+Z"));
        assert_eq!(Command::Redo.hint().as_deref(), Some("Ctrl+Y"));
        assert_eq!(Command::SelectAll.hint().as_deref(), Some("Ctrl+A"));
        assert_eq!(Command::CompareFiles.hint().as_deref(), Some("Ctrl+M"));
    }

    #[test]
    fn hidden_items_leave_no_stray_lines_headings_or_empty_menus() {
        let shown = visible_items(vec![
            Node::Separator,
            item("a"),
            Node::Separator,
            Node::Separator,
            item("b"),
            Node::Menu {
                label: "Empty".into(),
                icon: None,
                disabled: false,
                items: vec![Node::Separator],
            },
            Node::Separator,
        ]);
        assert_eq!(labels(&shown), ["a", "-", "b"]);
    }

    #[test]
    fn lines_left_at_the_end_by_dropped_items_all_go() {
        let empty = || Node::Menu {
            label: "Empty".into(),
            icon: None,
            disabled: false,
            items: vec![],
        };
        let shown = visible_items(vec![item("a"), Node::Separator, empty(), Node::Separator, empty()]);
        assert_eq!(labels(&shown), ["a"]);
    }

    #[test]
    fn a_heading_needs_something_under_it_and_a_strip_needs_buttons() {
        let shown = visible_items(vec![
            Node::Strip(vec![]),
            Node::Heading("Columns".into()),
            Node::Separator,
            Node::Heading("Sort".into()),
            item("a"),
            Node::Heading("Last".into()),
        ]);
        assert_eq!(labels(&shown), ["# Sort", "a"]);
    }

    #[test]
    fn no_line_follows_the_strip_or_comes_before_a_heading() {
        let strip = Node::Strip(vec![Entry::task("Copy".into(), IconName::Copy, Task::RefreshDrives)]);
        let shown = visible_items(vec![
            strip,
            Node::Separator,
            item("a"),
            Node::Separator,
            Node::Heading("H".into()),
            item("b"),
        ]);
        assert_eq!(labels(&shown), ["[1]", "a", "# H", "b"]);
    }

    #[test]
    fn submenus_are_cleaned_too() {
        let shown = visible_items(vec![Node::Menu {
            label: "More".into(),
            icon: None,
            disabled: false,
            items: vec![Node::Separator, item("x"), Node::Separator],
        }]);
        match &shown[0] {
            Node::Menu { items, .. } => assert_eq!(labels(items), ["x"]),
            other => panic!("{other:?}"),
        }
    }
}
