//! The rows of Glint's right-click menus: which of them a person wants, and in what order.
//!
//! There are four menus ([`RowMenu`]), each with rows of its own. [`RowMenu::usual`] is what one has at most, in the order
//! it comes in: rows, the lines and headings between them, and below [`Slot::UnderMore`] what is under More. The settings
//! keep a [`MenuLayout`] for each: the rows that are hidden, and the order once something was moved, all by names that are
//! never translated and never changed ([`MenuRow::code`]).
//!
//! An order that was kept has no place for a row that a later version adds, or for a plugin added since: such a row stands
//! beside the one that it comes beside in the usual order ([`MenuLayout::whole`]).

use crate::english;
use serde::{Deserialize, Serialize};

/// A right-click menu of Glint's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowMenu {
    /// Of what is selected, when a file is among it.
    Files,
    /// Of what is selected, when it is only folders.
    Folders,
    /// Of the empty space in the folder that is open.
    Space,
    /// Of a place in the sidebar, a drive of This PC or another folder that isn't in a list.
    Places,
}

/// A heading in a menu, over the rows of one kind of file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuHeading {
    /// Over what is done to pictures.
    Picture,
    /// Over what is for programs and downloaded files.
    Program,
    /// Over what is for a disk image.
    DiskImage,
    /// Over what is for a file of a cloud service.
    Cloud,
}

impl MenuHeading {
    const ALL: [Self; 4] = [Self::Picture, Self::Program, Self::DiskImage, Self::Cloud];

    /// What an order in the settings has for it.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Picture => "#picture",
            Self::Program => "#program",
            Self::DiskImage => "#diskImage",
            Self::Cloud => "#cloud",
        }
    }

    /// What it says, in English.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Picture => english!("Picture"),
            Self::Program => english!("Program"),
            Self::DiskImage => english!("Disk image"),
            Self::Cloud => english!("Cloud file"),
        }
    }
}

/// Declares [`MenuRow`]: each row with the name the settings keep it by, and what the list in Settings calls it.
macro_rules! menu_rows {
    ($($row:ident = $code:literal, $title:expr;)*) => {
        /// A row of a menu, or several that belong together.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum MenuRow {
            $(#[doc = concat!("`", $code, "`.")] $row,)*
        }

        impl MenuRow {
            /// Every row there is.
            pub const ALL: &'static [Self] = &[$(Self::$row,)*];

            /// What the settings file keeps it by. Never translated, and never changed: an old file has it.
            #[must_use]
            pub fn code(self) -> &'static str {
                match self {
                    $(Self::$row => $code,)*
                }
            }

            /// What the list in Settings calls it, in English.
            #[must_use]
            pub fn title(self) -> &'static str {
                match self {
                    $(Self::$row => $title,)*
                }
            }
        }
    };
}

menu_rows! {
    // For translators: the small buttons at the top of a right-click menu.
    Buttons = "buttons", english!("Quick buttons");
    // For translators: the colored dots of the labels, near the top of a right-click menu.
    Labels = "labels", english!("Label dots");
    Open = "open", english!("Open");
    FileLocation = "fileLocation", english!("Open file location");
    ForgetRecent = "forgetRecent", english!("Remove from Recent");
    Extracted = "extracted", english!("Open extracted folder");
    Extract = "extract", english!("Extract here");
    ItsApp = "itsApp", english!("Open with its app");
    NewTab = "newTab", english!("Open in new tab");
    OtherPane = "otherPane", english!("Open in the other pane");
    SideBySide = "sideBySide", english!("Open side by side");
    Terminal = "terminal", english!("Open in Terminal");
    OpenWith = "openWith", english!("Open with…");
    // For translators: a row of a right-click menu, "Open with" and the name of the editor that Settings name.
    Editor = "editor", english!("Open with your editor");
    QuickLook = "quickLook", english!("Quick Look");
    Commands = "commands", english!("Your own commands");
    RotateRight = "rotateRight", english!("Rotate right");
    RotateLeft = "rotateLeft", english!("Rotate left");
    Desktop = "desktop", english!("Set as desktop background");
    TextInPicture = "textInPicture", english!("Copy the text in it");
    AsAdmin = "asAdmin", english!("Run as administrator");
    Unblock = "unblock", english!("Unblock");
    Mount = "mount", english!("Mount");
    KeepOnDevice = "keepOnDevice", english!("Always keep on this device");
    FreeSpace = "freeSpace", english!("Free up space");
    SendTo = "sendTo", english!("Move or copy to");
    CopyAcross = "copyAcross", english!("Copy to the other pane");
    MoveAcross = "moveAcross", english!("Move to the other pane");
    GroupMany = "groupMany", english!("Put in a new folder");
    TakeOut = "takeOut", english!("Take everything out of the folder");
    Compress = "compress", english!("Compress to");
    Compare = "compare", english!("Compare");
    RenameMany = "renameMany", english!("Rename several items");
    RenameManyAs = "renameManyAs", english!("Rename as");
    More = "more", english!("More");
    Properties = "properties", english!("Properties");
    WindowsMenu = "windowsMenu", english!("Show more options");
    ArchiveInTab = "archiveInTab", english!("Open in new tab");
    ArchiveWith = "archiveWith", english!("Open with…");
    AsArchive = "asArchive", english!("Open as archive");
    ExtractInside = "extractInside", english!("Extract here");
    CopyPicture = "copyPicture", english!("Copy picture");
    Wallpaper = "wallpaper", english!("Set as Glint's wallpaper");
    NewWindow = "newWindow", english!("Open in new window");
    ShowInExplorer = "showInExplorer", english!("Show in File Explorer");
    Versions = "versions", english!("Previous versions…");
    SlashedPath = "slashedPath", english!("Copy path with forward slashes");
    OpenIn = "openIn", english!("Open in");
    Marks = "marks", english!("Marks");
    // For translators: a row of a folder's right-click menu, which opens a dialog where the folder gets an icon of its own.
    FolderIcon = "folderIcon", english!("Folder icon…");
    RenameFolder = "renameFolder", english!("Rename items in this folder…");
    RenameOneAs = "renameOneAs", english!("Rename as");
    GroupOne = "groupOne", english!("Put in a new folder");
    SearchHere = "searchHere", english!("Search here");
    DiskUsage = "diskUsage", english!("Disk usage");
    Inspect = "inspect", english!("Inspect & check");
    CleanUp = "cleanUp", english!("Clean up…");
    EditConnection = "editConnection", english!("Edit the connection…");
    RemoveConnection = "removeConnection", english!("Remove the connection…");
    NewFolder = "newFolder", english!("New folder");
    New = "new", english!("New");
    Paste = "paste", english!("Paste");
    SelectAll = "selectAll", english!("Select all");
    // For translators: a row of a right-click menu that selects again what a click dropped, "Select 3 items again" there.
    Reselect = "reselect", english!("Select the same items again");
    View = "view", english!("View");
    SortBy = "sortBy", english!("Sort by");
    GroupBy = "groupBy", english!("Group by");
    FolderSizes = "folderSizes", english!("Folder sizes");
    OpenInExplorer = "openInExplorer", english!("Open in File Explorer");
    PasteQueued = "pasteQueued", english!("Paste with the copy queue");
    PasteLink = "pasteLink", english!("Paste as link");
    TimeMachine = "timeMachine", english!("Time Machine scrubber");
    History = "history", english!("Moved and deleted here");
    Eject = "eject", english!("Safely eject");
    NamePin = "namePin", english!("Rename in sidebar…");
    HidePlace = "hidePlace", english!("Hide from sidebar");
    PinUp = "pinUp", english!("Move up in sidebar");
    PinDown = "pinDown", english!("Move down in sidebar");
    // For translators: a row of a right-click menu that puts a pinned place in Quick access, or back in Pinned.
    PinElsewhere = "pinElsewhere", english!("Move to another section of the sidebar");
}

/// One thing in the order that a menu comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A row, and in English when it is there. None: always, or nearly.
    Row(MenuRow, Option<&'static str>),
    /// Where the rows of plugins come, one each.
    Plugins,
    /// A line between two groups of rows.
    Line,
    /// A heading, which starts a group.
    Heading(MenuHeading),
    /// What comes after it is under More.
    UnderMore,
}

const fn always(row: MenuRow) -> Slot {
    Slot::Row(row, None)
}

const fn when(row: MenuRow, when: &'static str) -> Slot {
    Slot::Row(row, Some(when))
}

const FOUND_ELSEWHERE: &str = english!("In search results, Recent and the Gallery");
const IN_RECENT: &str = english!("In Recent");
const ARCHIVE: &str = english!("For an archive");
const SEVERAL: &str = english!("With several items selected");
const FOLDERS_AMONG: &str = english!("With folders among several items");
const ONE: &str = english!("With one item selected");
const ONE_FOLDER: &str = english!("With one folder selected");
const ONE_FILE: &str = english!("With one file selected");
const PICTURE: &str = english!("For a picture");
const CLOUD: &str = english!("For what a cloud service such as OneDrive keeps");
const PANES: &str = english!("While another pane is open");
const COMMANDS: &str = english!("Once you add some. They stay together, in the order they have there");
const MORE: &str = english!("Has the rows listed below it. When only one is left, that row takes its place");
const OPENERS: &str = english!("When Glint finds code editors or terminals on this PC");
const QUICK_RENAMES: &str = english!("With several items selected, once you have quick renames");
const QUICK_RENAME: &str = english!("With one item selected, once you have quick renames");
const PINNED: &str = english!("For a pinned place");
const CONNECTION: &str = english!("For a connection to another computer");
const CLIPBOARD: &str = english!("While files are on the clipboard");

/// The menu of what is selected, when a file is among it.
const FILES: &[Slot] = {
    use MenuRow as R;
    &[
        always(R::Buttons),
        always(R::Labels),
        always(R::Open),
        when(R::FileLocation, FOUND_ELSEWHERE),
        when(R::ForgetRecent, IN_RECENT),
        when(R::Extracted, english!("For an archive that was extracted before")),
        when(R::Extract, ARCHIVE),
        when(R::ItsApp, ARCHIVE),
        when(R::NewTab, FOLDERS_AMONG),
        when(R::SideBySide, FOLDERS_AMONG),
        when(R::OpenWith, ONE_FILE),
        when(
            R::Editor,
            english!("With one file selected, once Settings name an editor"),
        ),
        when(R::QuickLook, ONE_FILE),
        Slot::Line,
        when(R::Commands, COMMANDS),
        Slot::Plugins,
        Slot::Heading(MenuHeading::Picture),
        when(R::RotateRight, PICTURE),
        when(R::RotateLeft, PICTURE),
        when(R::Desktop, PICTURE),
        when(R::TextInPicture, PICTURE),
        Slot::Heading(MenuHeading::Program),
        when(R::AsAdmin, english!("For a program or a script")),
        when(R::Unblock, english!("For a downloaded file that Windows blocks")),
        Slot::Heading(MenuHeading::DiskImage),
        when(R::Mount, english!("For a disk image, such as an ISO file")),
        Slot::Heading(MenuHeading::Cloud),
        when(R::KeepOnDevice, CLOUD),
        when(R::FreeSpace, CLOUD),
        Slot::Line,
        always(R::SendTo),
        when(R::CopyAcross, PANES),
        when(R::MoveAcross, PANES),
        when(R::GroupMany, SEVERAL),
        always(R::Compress),
        when(
            R::Compare,
            english!("With two files selected, here or one in each pane"),
        ),
        when(R::RenameMany, SEVERAL),
        when(R::RenameManyAs, QUICK_RENAMES),
        when(R::More, MORE),
        Slot::Line,
        always(R::Properties),
        always(R::WindowsMenu),
        Slot::UnderMore,
        when(R::ArchiveInTab, ARCHIVE),
        when(R::ArchiveWith, ARCHIVE),
        when(
            R::AsArchive,
            english!("For a Word document and other files that are archives inside"),
        ),
        when(
            R::ExtractInside,
            english!("For a Word document and other files that are archives inside"),
        ),
        when(R::CopyPicture, PICTURE),
        when(R::Wallpaper, PICTURE),
        always(R::ShowInExplorer),
        when(R::Versions, ONE),
        always(R::SlashedPath),
        Slot::Line,
        when(R::OpenIn, OPENERS),
        always(R::Marks),
        when(R::RenameFolder, ONE),
        when(R::RenameOneAs, QUICK_RENAME),
        when(R::GroupOne, ONE),
        Slot::Line,
        when(R::Inspect, ONE_FILE),
    ]
};

/// The menu of what is selected, when it is only folders.
const FOLDERS: &[Slot] = {
    use MenuRow as R;
    &[
        always(R::Buttons),
        always(R::Labels),
        always(R::Open),
        when(R::FileLocation, FOUND_ELSEWHERE),
        when(R::ForgetRecent, IN_RECENT),
        always(R::NewTab),
        when(R::OtherPane, PANES),
        always(R::SideBySide),
        when(R::Terminal, ONE_FOLDER),
        Slot::Line,
        when(R::Commands, COMMANDS),
        Slot::Plugins,
        Slot::Heading(MenuHeading::Cloud),
        when(R::KeepOnDevice, CLOUD),
        when(R::FreeSpace, CLOUD),
        Slot::Line,
        always(R::SendTo),
        when(R::CopyAcross, PANES),
        when(R::MoveAcross, PANES),
        when(R::GroupMany, SEVERAL),
        when(R::TakeOut, english!("With one folder selected that isn't empty")),
        always(R::Compress),
        when(R::RenameMany, SEVERAL),
        when(R::RenameManyAs, QUICK_RENAMES),
        when(R::More, MORE),
        Slot::Line,
        always(R::Properties),
        always(R::WindowsMenu),
        Slot::UnderMore,
        when(R::QuickLook, ONE_FOLDER),
        when(R::NewWindow, ONE_FOLDER),
        always(R::ShowInExplorer),
        when(R::Versions, ONE_FOLDER),
        always(R::SlashedPath),
        Slot::Line,
        when(R::OpenIn, OPENERS),
        always(R::Marks),
        when(R::FolderIcon, ONE_FOLDER),
        when(R::RenameFolder, ONE_FOLDER),
        when(R::RenameOneAs, QUICK_RENAME),
        when(R::GroupOne, ONE_FOLDER),
        when(R::SearchHere, ONE_FOLDER),
        when(R::DiskUsage, ONE_FOLDER),
        Slot::Line,
        when(R::Inspect, ONE_FOLDER),
        when(R::CleanUp, ONE_FOLDER),
    ]
};

/// The menu of the empty space in the folder that is open.
const SPACE: &[Slot] = {
    use MenuRow as R;
    &[
        always(R::Buttons),
        when(R::EditConnection, CONNECTION),
        when(R::RemoveConnection, CONNECTION),
        always(R::NewFolder),
        always(R::New),
        when(R::Paste, CLIPBOARD),
        always(R::SelectAll),
        when(R::Reselect, english!("After a click dropped the selection")),
        Slot::Line,
        always(R::View),
        always(R::SortBy),
        always(R::GroupBy),
        Slot::Line,
        always(R::Terminal),
        when(R::Commands, COMMANDS),
        Slot::Plugins,
        Slot::Line,
        always(R::SearchHere),
        always(R::FolderSizes),
        always(R::CleanUp),
        Slot::Line,
        when(R::More, MORE),
        Slot::Line,
        always(R::Properties),
        always(R::WindowsMenu),
        Slot::UnderMore,
        always(R::OpenInExplorer),
        Slot::Line,
        when(R::OpenIn, OPENERS),
        Slot::Line,
        always(R::PasteQueued),
        when(R::PasteLink, CLIPBOARD),
        Slot::Line,
        always(R::DiskUsage),
        always(R::TimeMachine),
        always(R::History),
        always(R::Versions),
        Slot::Line,
        always(R::Inspect),
    ]
};

/// The menu of a place in the sidebar, a drive of This PC or another folder that isn't in a list.
const PLACES: &[Slot] = {
    use MenuRow as R;
    &[
        always(R::Buttons),
        always(R::Open),
        always(R::NewTab),
        always(R::SideBySide),
        when(R::Eject, english!("For a USB drive or a disc")),
        when(R::NamePin, PINNED),
        when(
            R::HidePlace,
            english!("For a place that Glint has in the sidebar itself"),
        ),
        when(R::EditConnection, CONNECTION),
        when(R::RemoveConnection, CONNECTION),
        Slot::Line,
        always(R::Terminal),
        when(R::Commands, COMMANDS),
        Slot::Plugins,
        Slot::Line,
        always(R::SearchHere),
        always(R::DiskUsage),
        always(R::CleanUp),
        Slot::Line,
        when(R::More, MORE),
        Slot::Line,
        always(R::Properties),
        always(R::WindowsMenu),
        Slot::UnderMore,
        always(R::OpenInExplorer),
        Slot::Line,
        when(R::PinUp, PINNED),
        when(R::PinDown, PINNED),
        when(R::PinElsewhere, PINNED),
        Slot::Line,
        when(R::OpenIn, OPENERS),
        Slot::Line,
        when(R::PasteLink, CLIPBOARD),
        Slot::Line,
        always(R::TimeMachine),
        always(R::History),
        always(R::Versions),
        Slot::Line,
        always(R::Inspect),
    ]
};

/// What an order has for a line, and for where More's own rows begin.
const LINE: &str = "-";
const UNDER_MORE: &str = "moreBelow";
/// What comes before a plugin's id in its row's name.
const OF_PLUGIN: &str = "plugin:";

impl RowMenu {
    /// The menus, as Settings list them.
    pub const ALL: [Self; 4] = [Self::Files, Self::Folders, Self::Space, Self::Places];

    /// All that it can have, in the order that comes in.
    #[must_use]
    pub fn usual(self) -> &'static [Slot] {
        match self {
            Self::Files => FILES,
            Self::Folders => FOLDERS,
            Self::Space => SPACE,
            Self::Places => PLACES,
        }
    }

    /// What the choice in Settings calls it, in English.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Files => english!("Files"),
            Self::Folders => english!("Folders"),
            Self::Space => english!("Empty space"),
            Self::Places => english!("Places"),
        }
    }

    /// The names that an order of it has when nothing was moved, with a row for each of `plugins`.
    fn usual_codes(self, plugins: &[&str]) -> Vec<String> {
        let mut codes = Vec::new();
        for slot in self.usual() {
            match *slot {
                Slot::Row(row, _) if row.is_first() => {}
                Slot::Row(row, _) => codes.push(row.code().to_owned()),
                Slot::Plugins => codes.extend(plugins.iter().map(|id| plugin_code(id))),
                Slot::Line => codes.push(LINE.to_owned()),
                Slot::Heading(heading) => codes.push(heading.code().to_owned()),
                Slot::UnderMore => codes.push(UNDER_MORE.to_owned()),
            }
        }
        codes
    }

    /// The heading that `row` comes under when nothing was moved.
    fn heading_of(self, row: MenuRow) -> Option<MenuHeading> {
        let mut heading = None;
        for slot in self.usual() {
            match *slot {
                Slot::Heading(now) => heading = Some(now),
                Slot::Line | Slot::UnderMore => heading = None,
                Slot::Row(now, _) if now == row => return heading,
                Slot::Row(..) | Slot::Plugins => {}
            }
        }
        None
    }

    /// What `code`, one of the names in an order, stands for in this menu.
    #[must_use]
    pub fn read(self, code: &str) -> Spot<'_> {
        if code == LINE {
            return Spot::Line;
        }
        if code == UNDER_MORE {
            return Spot::UnderMore;
        }
        if let Some(id) = code.strip_prefix(OF_PLUGIN) {
            return Spot::Plugin(id);
        }
        if let Some(heading) = MenuHeading::ALL.into_iter().find(|heading| heading.code() == code) {
            return Spot::Heading(heading);
        }
        let mut rows = self.usual().iter().filter_map(|slot| match *slot {
            Slot::Row(row, when) if row.code() == code => Some(Spot::Row(row, when)),
            _ => None,
        });
        rows.next().unwrap_or(Spot::Unknown)
    }
}

impl MenuRow {
    /// Whether it always comes first: it can be hidden and not moved, and no order has it.
    #[must_use]
    pub fn is_first(self) -> bool {
        matches!(self, Self::Buttons | Self::Labels)
    }
}

/// The name of the row of the plugin `id`.
#[must_use]
pub fn plugin_code(id: &str) -> String {
    format!("{OF_PLUGIN}{id}")
}

/// What a name in an order stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot<'a> {
    /// A row, and when it is there ([`Slot::Row`]).
    Row(MenuRow, Option<&'static str>),
    /// The row of the plugin with this id, which may not be there any more.
    Plugin(&'a str),
    /// A line.
    Line,
    /// A heading.
    Heading(MenuHeading),
    /// What comes after it is under More.
    UnderMore,
    /// Nothing in this version: a newer one wrote it.
    Unknown,
}

/// What a person changed about one menu's rows. Empty while nothing is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MenuLayout {
    /// The names of the rows that aren't wanted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
    /// The names of the rows, lines and headings from the top down, once one was moved.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
}

/// What is under More and what is before it, as [`MenuLayout::arrange`] puts a menu's rows.
#[derive(Debug, PartialEq, Eq)]
pub struct Arranged<T> {
    /// What is in the menu itself.
    pub main: Vec<Placed<T>>,
    /// What is under More.
    pub more: Vec<Placed<T>>,
    /// How many of `main` come before More.
    pub more_at: usize,
}

/// One thing in a menu whose order was changed.
#[derive(Debug, PartialEq, Eq)]
pub enum Placed<T> {
    /// A row.
    Row(T),
    /// A line.
    Line,
    /// A heading.
    Heading(MenuHeading),
}

impl MenuLayout {
    /// Whether nothing is changed.
    #[must_use]
    pub fn is_usual(&self) -> bool {
        self.hidden.is_empty() && self.order.is_empty()
    }

    /// Whether the row called `code` is hidden.
    #[must_use]
    pub fn is_hidden(&self, code: &str) -> bool {
        self.hidden.iter().any(|hidden| hidden == code)
    }

    /// Whether the row called `code` isn't in `menu`, whose whole order is `order`: it is hidden, or More is, which it is
    /// under.
    #[must_use]
    pub fn is_out(&self, menu: RowMenu, order: &[String], code: &str) -> bool {
        if self.is_hidden(code) {
            return true;
        }
        let place = |code: &str| order.iter().position(|here| here == code);
        let is_under_more = place(code).zip(place(UNDER_MORE)).is_some_and(|(at, more)| at > more);
        let has_more = matches!(menu.read(MenuRow::More.code()), Spot::Row(..));
        is_under_more && has_more && self.is_hidden(MenuRow::More.code())
    }

    /// Hides the row called `code`, or shows it again.
    pub fn set_hidden(&mut self, code: &str, hide: bool) {
        self.hidden.retain(|hidden| hidden != code);
        if hide {
            self.hidden.push(code.to_owned());
        }
    }

    /// The whole order of `menu`: what was kept, each row once, and what that doesn't have, beside what it comes beside
    /// when nothing was moved. A name this version doesn't know keeps its place, as does the row of a plugin that isn't
    /// among `plugins`.
    #[must_use]
    pub fn whole(&self, menu: RowMenu, plugins: &[&str]) -> Vec<String> {
        let usual = menu.usual_codes(plugins);
        if self.order.is_empty() {
            return usual;
        }
        let mut order: Vec<String> = Vec::with_capacity(usual.len());
        for code in &self.order {
            if code == LINE || !order.contains(code) {
                order.push(code.clone());
            }
        }
        if !order.iter().any(|code| code == UNDER_MORE) {
            let below = usual.iter().rev().take_while(|code| *code != UNDER_MORE);
            let below: Vec<&String> = below.filter(|code| *code != LINE).collect();
            let at = order.iter().position(|code| below.contains(&code));
            order.insert(at.unwrap_or(order.len()), UNDER_MORE.to_owned());
        }
        for (nth, code) in usual.iter().enumerate() {
            if code != LINE && !order.contains(code) {
                insert_beside(&mut order, code, &usual, nth);
            }
        }
        keep_more_above(&mut order);
        order
    }

    /// Moves what is at `from` in the whole order to `to`, which makes room towards where it came from.
    pub fn move_to(&mut self, menu: RowMenu, plugins: &[&str], from: usize, to: usize) {
        let mut order = self.whole(menu, plugins);
        if from >= order.len() || to >= order.len() {
            return;
        }
        let moved = order.remove(from);
        order.insert(to, moved);
        keep_more_above(&mut order);
        // The order they come in isn't kept, so that a row of a later version stands where that one has it.
        if order == menu.usual_codes(plugins) {
            order.clear();
        }
        self.order = order;
    }

    /// Puts `rows`, those that `menu` has for one right-click, each with its name, in the order that was kept. Rows that
    /// share a name stay together. What is hidden has to be out of them already.
    ///
    /// A heading stands only over a row of its kind. Where others were put under it, a line takes its place.
    #[must_use]
    pub fn arrange<T>(&self, menu: RowMenu, plugins: &[&str], rows: Vec<(String, T)>) -> Arranged<T> {
        let order = self.whole(menu, plugins);
        let has = |code: &String| rows.iter().any(|(name, _)| name == code);
        let is_over_its_own = |at: usize, heading: MenuHeading| {
            let under = order.iter().skip(at + 1);
            let mut under = under
                .take_while(|code| !matches!(menu.read(code), Spot::Line | Spot::Heading(_) | Spot::UnderMore))
                .filter(|code| has(code));
            under.next().is_some_and(|first| match menu.read(first) {
                Spot::Row(row, _) => menu.heading_of(row) == Some(heading),
                _ => false,
            })
        };
        let headed: Vec<bool> = order
            .iter()
            .enumerate()
            .map(|(at, code)| match menu.read(code) {
                Spot::Heading(heading) => is_over_its_own(at, heading),
                _ => false,
            })
            .collect();
        let mut rows: Vec<(String, Option<T>)> = rows.into_iter().map(|(code, row)| (code, Some(row))).collect();
        let mut taken = |code: &str| -> Vec<Placed<T>> {
            let named = rows.iter_mut().filter(|(name, _)| name == code);
            named.filter_map(|(_, row)| row.take()).map(Placed::Row).collect()
        };
        let mut arranged = Arranged {
            main: Vec::new(),
            more: Vec::new(),
            more_at: 0,
        };
        let mut is_under_more = false;
        for (code, is_headed) in order.iter().zip(headed) {
            let part = if is_under_more {
                &mut arranged.more
            } else {
                &mut arranged.main
            };
            match menu.read(code) {
                Spot::UnderMore => is_under_more = true,
                Spot::Heading(heading) if is_headed => part.push(Placed::Heading(heading)),
                // A line stands in for a heading that has none of its rows under it.
                Spot::Line | Spot::Heading(_) => part.push(Placed::Line),
                Spot::Row(MenuRow::More, _) => arranged.more_at = arranged.main.len(),
                Spot::Row(..) | Spot::Plugin(_) => part.extend(taken(code)),
                Spot::Unknown => {}
            }
        }
        arranged
    }
}

/// Puts `code`, the `nth` of `usual`, in `order`: beside a row of its group that is there, or else in a group of its own
/// after the one that comes before it. The row of a plugin may have been taken anywhere, so it only shows the place where
/// its group has nothing else.
fn insert_beside(order: &mut Vec<String>, code: &str, usual: &[String], nth: usize) {
    let place = |code: &String| order.iter().position(|here| here == code);
    let ends_group = |code: &&String| *code == LINE || *code == UNDER_MORE;
    let before = usual.iter().take(nth).rev();
    // A heading is the first of its group.
    let mut of_group = Vec::new();
    for code in before.clone().take_while(|code| !ends_group(code)) {
        of_group.push(code);
        if code.starts_with('#') {
            break;
        }
    }
    let after = usual.iter().skip(nth + 1);
    let mut after = after.take_while(|code| !ends_group(code) && !code.starts_with('#'));
    let (plugins, others): (Vec<_>, Vec<_>) = of_group.into_iter().partition(|code| code.starts_with(OF_PLUGIN));
    let past_plugins = |at: usize| {
        let there = order.iter().skip(at + 1);
        at + 1 + there.take_while(|code| code.starts_with(OF_PLUGIN)).count()
    };
    let at = others.into_iter().find_map(place).map(past_plugins);
    let at = at.or_else(|| plugins.into_iter().find_map(place).map(|at| at + 1));
    if let Some(at) = at.or_else(|| after.find_map(place)) {
        order.insert(at, code.to_owned());
        return;
    }
    let at = before
        .filter(|code| *code != LINE)
        .find_map(place)
        .map_or(0, |at| at + 1);
    order.splice(at..at, [LINE, code, LINE].map(str::to_owned));
}

/// Has More itself before what is under it.
fn keep_more_above(order: &mut Vec<String>) {
    let place = |code: &str| order.iter().position(|here| here == code);
    if let (Some(more), Some(under)) = (place(MenuRow::More.code()), place(UNDER_MORE))
        && more > under
    {
        let more = order.remove(more);
        order.insert(under, more);
    }
}

/// What a person changed about the rows of the four menus.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MenuRows {
    /// About [`RowMenu::Files`].
    #[serde(skip_serializing_if = "MenuLayout::is_usual")]
    pub files: MenuLayout,
    /// About [`RowMenu::Folders`].
    #[serde(skip_serializing_if = "MenuLayout::is_usual")]
    pub folders: MenuLayout,
    /// About [`RowMenu::Space`].
    #[serde(skip_serializing_if = "MenuLayout::is_usual")]
    pub space: MenuLayout,
    /// About [`RowMenu::Places`].
    #[serde(skip_serializing_if = "MenuLayout::is_usual")]
    pub places: MenuLayout,
}

impl MenuRows {
    /// What was changed about `menu`.
    #[must_use]
    pub fn of(&self, menu: RowMenu) -> &MenuLayout {
        match menu {
            RowMenu::Files => &self.files,
            RowMenu::Folders => &self.folders,
            RowMenu::Space => &self.space,
            RowMenu::Places => &self.places,
        }
    }

    /// The same, to change it.
    pub fn of_mut(&mut self, menu: RowMenu) -> &mut MenuLayout {
        match menu {
            RowMenu::Files => &mut self.files,
            RowMenu::Folders => &mut self.folders,
            RowMenu::Space => &mut self.space,
            RowMenu::Places => &mut self.places,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn codes(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_owned()).collect()
    }

    /// Where `code` is in the whole order.
    fn place(layout: &MenuLayout, menu: RowMenu, plugins: &[&str], code: &str) -> usize {
        let whole = layout.whole(menu, plugins);
        whole.iter().position(|here| here == code).expect(code)
    }

    /// `layout` once `code` was moved to where `to` stands.
    fn moved(layout: &mut MenuLayout, menu: RowMenu, plugins: &[&str], code: &str, to: &str) {
        let (from, to) = (place(layout, menu, plugins, code), place(layout, menu, plugins, to));
        layout.move_to(menu, plugins, from, to);
    }

    fn word(placed: &Placed<&str>) -> String {
        match placed {
            Placed::Row(code) => (*code).to_owned(),
            Placed::Line => "-".to_owned(),
            Placed::Heading(heading) => heading.code().to_owned(),
        }
    }

    /// `rows` as `layout` puts them: `-` is a line, and `[` starts what is under More.
    fn drawn(layout: &MenuLayout, menu: RowMenu, plugins: &[&str], rows: &[&str]) -> String {
        let rows = rows.iter().map(|code| ((*code).to_owned(), *code)).collect();
        let Arranged { main, more, more_at } = layout.arrange(menu, plugins, rows);
        let mut words: Vec<String> = main.iter().map(word).collect();
        words.insert(
            more_at,
            format!("[{}]", more.iter().map(word).collect::<Vec<_>>().join(" ")),
        );
        let mut line = words.join(" ");
        while line.contains("- -") {
            line = line.replace("- -", "-");
        }
        line
    }

    #[test]
    fn each_row_has_a_name_of_its_own_and_stands_once_in_a_menu() {
        let names: HashSet<&str> = MenuRow::ALL.iter().map(|row| row.code()).collect();
        assert_eq!(names.len(), MenuRow::ALL.len());
        let mut used = HashSet::new();
        for menu in RowMenu::ALL {
            let rows = menu.usual().iter().filter_map(|slot| match slot {
                Slot::Row(row, _) => Some(*row),
                _ => None,
            });
            let rows: Vec<MenuRow> = rows.collect();
            assert_eq!(rows.iter().collect::<HashSet<_>>().len(), rows.len(), "{menu:?}");
            for row in rows {
                assert_eq!(menu.read(row.code()), menu.read(row.code()));
                assert!(matches!(menu.read(row.code()), Spot::Row(read, _) if read == row));
                used.insert(row);
            }
            let has = |slot: Slot| menu.usual().iter().filter(|here| **here == slot).count() == 1;
            assert!(has(Slot::UnderMore) && has(Slot::Plugins), "{menu:?}");
        }
        assert_eq!(used.len(), MenuRow::ALL.len(), "a row that no menu has");
    }

    #[test]
    fn a_name_that_is_no_row_of_the_menu_is_unknown_there() {
        assert_eq!(RowMenu::Files.read("newFolder"), Spot::Unknown);
        assert!(matches!(RowMenu::Space.read("newFolder"), Spot::Row(..)));
        assert_eq!(RowMenu::Files.read("fromTheFuture"), Spot::Unknown);
        assert_eq!(RowMenu::Files.read("plugin:git"), Spot::Plugin("git"));
    }

    #[test]
    fn a_row_is_hidden_and_shown_again_by_its_name() {
        let mut layout = MenuLayout::default();
        layout.set_hidden("compress", true);
        layout.set_hidden("compress", true);
        assert_eq!(layout.hidden, ["compress"]);
        assert!(layout.is_hidden("compress") && !layout.is_hidden("open") && !layout.is_usual());
        layout.set_hidden("compress", false);
        assert!(layout.is_usual());
    }

    #[test]
    fn what_is_under_a_more_that_is_hidden_is_out_with_it() {
        let menu = RowMenu::Files;
        let mut layout = MenuLayout::default();
        layout.set_hidden("compress", true);
        layout.set_hidden("more", true);
        moved(&mut layout, menu, &[], "marks", "open");
        let order = layout.whole(menu, &[]);
        let out = |code: &str| layout.is_out(menu, &order, code);
        assert!(out("compress") && out("more") && out("inspect"));
        assert!(!out("open") && !out("marks") && !out("buttons"));
    }

    #[test]
    fn a_row_takes_the_place_of_another_and_the_usual_order_is_not_kept() {
        let menu = RowMenu::Files;
        let mut layout = MenuLayout::default();
        moved(&mut layout, menu, &[], "properties", "open");
        assert_eq!(layout.whole(menu, &[])[..2], ["properties", "open"]);
        // Towards the end it comes after the one whose place it takes.
        moved(&mut layout, menu, &[], "open", "openWith");
        let at = place(&layout, menu, &[], "openWith");
        assert_eq!(layout.whole(menu, &[])[at + 1], "open");
        moved(&mut layout, menu, &[], "open", "fileLocation");
        let (from, to) = (0, place(&layout, menu, &[], "windowsMenu") - 1);
        layout.move_to(menu, &[], from, to);
        assert!(layout.is_usual(), "{:?}", layout.order);
        layout.move_to(menu, &[], 0, 1000);
        layout.move_to(menu, &[], 1000, 0);
        assert!(layout.is_usual());
    }

    #[test]
    fn a_row_goes_under_more_and_out_of_it_and_more_stays_above_what_it_has() {
        let menu = RowMenu::Folders;
        let rows = ["open", "newTab", "sendTo", "properties", "marks", "cleanUp"];
        let mut layout = MenuLayout::default();
        moved(&mut layout, menu, &[], "sendTo", "marks");
        moved(&mut layout, menu, &[], "cleanUp", "newTab");
        assert_eq!(
            drawn(&layout, menu, &[], &rows),
            "open cleanUp newTab - [- marks sendTo -] - properties"
        );
        moved(&mut layout, menu, &[], "more", "marks");
        let whole = layout.whole(menu, &[]);
        let at = whole.iter().position(|code| code == UNDER_MORE).expect("More has rows");
        assert_eq!(whole[at - 1], "more");
    }

    #[test]
    fn a_row_that_the_order_does_not_have_stands_beside_the_one_it_comes_beside() {
        let menu = RowMenu::Space;
        let mut layout = MenuLayout::default();
        moved(&mut layout, menu, &[], "properties", "newFolder");
        // As an older version wrote it.
        layout
            .order
            .retain(|code| code != "folderSizes" && code != "editConnection" && code != "openIn");
        let whole = layout.whole(menu, &[]);
        let after = |code: &str| whole[place(&layout, menu, &[], code) + 1].as_str();
        assert_eq!(after("searchHere"), "folderSizes");
        assert_eq!(after("editConnection"), "removeConnection");
        // The only one of its group stands between lines of its own.
        assert_eq!(after("openInExplorer"), "-");
        assert_eq!(after("openIn"), "-");
        assert_eq!(whole.iter().filter(|code| *code == "openIn").count(), 1);
    }

    #[test]
    fn a_plugin_added_since_stands_with_the_commands_and_one_that_is_gone_keeps_its_place() {
        let menu = RowMenu::Files;
        let mut layout = MenuLayout::default();
        moved(&mut layout, menu, &["git"], "plugin:git", "open");
        let rows = ["open", "commands", "plugin:git", "plugin:qr", "compress"];
        let with_both = drawn(&layout, menu, &["git", "qr"], &rows);
        assert_eq!(with_both, "plugin:git open - commands plugin:qr - compress [-] -");
        // Without the plugin for a while, and back.
        moved(&mut layout, menu, &[], "compress", "sendTo");
        assert_eq!(drawn(&layout, menu, &["git", "qr"], &rows), with_both);
    }

    #[test]
    fn rows_that_share_a_name_stay_together_in_their_own_order() {
        let menu = RowMenu::Files;
        let mut layout = MenuLayout::default();
        moved(&mut layout, menu, &[], "commands", "open");
        let rows = vec![
            ("commands".to_owned(), 1),
            ("open".to_owned(), 2),
            ("commands".to_owned(), 3),
        ];
        let main = layout.arrange(menu, &[], rows).main;
        assert_eq!(main[..3], [Placed::Row(1), Placed::Row(3), Placed::Row(2)]);
    }

    #[test]
    fn a_heading_stands_only_over_a_row_of_its_kind() {
        let menu = RowMenu::Files;
        let mut layout = MenuLayout::default();
        moved(&mut layout, menu, &[], "properties", "rotateRight");
        // Of a text file: the heading of pictures isn't over Properties.
        let words = drawn(&layout, menu, &[], &["open", "properties", "windowsMenu"]);
        assert_eq!(words, "open - properties - [-] - windowsMenu");
        moved(&mut layout, menu, &[], "properties", "rotateLeft");
        let words = drawn(&layout, menu, &[], &["open", "rotateRight", "rotateLeft", "properties"]);
        assert_eq!(words, "open - #picture rotateRight rotateLeft properties - [-] -");
    }

    #[test]
    fn an_order_written_by_hand_gives_a_whole_menu_all_the_same() {
        let layout = MenuLayout {
            hidden: Vec::new(),
            order: codes(&["marks", "open", "open", "nonsense", "-", "properties"]),
        };
        for menu in RowMenu::ALL {
            let whole = layout.whole(menu, &["git"]);
            for code in menu.usual_codes(&["git"]) {
                let count = whole.iter().filter(|here| **here == code).count();
                assert!(count == 1 || code == LINE, "{menu:?}: {code} {count} times");
            }
            assert!(whole.contains(&"nonsense".to_owned()));
        }
    }

    #[test]
    fn what_is_changed_is_read_back_and_what_is_not_leaves_nothing() {
        let mut rows = MenuRows::default();
        assert_eq!(serde_json::to_string(&rows).expect("json"), "{}");
        rows.of_mut(RowMenu::Places).set_hidden("cleanUp", true);
        rows.of_mut(RowMenu::Space).move_to(RowMenu::Space, &[], 0, 3);
        let text = serde_json::to_string(&rows).expect("json");
        assert!(text.contains(r#""places":{"hidden":["cleanUp"]}"#), "{text}");
        assert!(!text.contains("files"), "{text}");
        assert_eq!(serde_json::from_str::<MenuRows>(&text).expect("read"), rows);
        assert!(rows.of(RowMenu::Files).is_usual());
    }
}
