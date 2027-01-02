//! Glint's commands as Settings → Keyboard shortcuts lists them, and the names that their keys are saved under.

use crate::actions;
use crate::i18n;
use glint_model::english;
use glint_model::mosaic::Side;
use gpui_kit::{Action, SharedString};
use std::collections::HashMap;
use std::sync::LazyLock;

/// What a command is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Going to a folder, and through what was shown.
    Going,
    /// What is done to the files.
    Files,
    /// The labels, the tags and the comments of the files.
    Marks,
    /// How the files are shown.
    View,
    /// The tabs and the windows.
    Tabs,
    /// The panes.
    Panes,
    /// The search box.
    Search,
    /// Glint's own pages, and what it can be made to look like.
    Glint,
    /// What a preview has keys for.
    Preview,
    /// The comparison of two files.
    Comparison,
}

impl Group {
    /// All of them, in the order in which they are listed.
    pub const ALL: [Self; 10] = [
        Self::Going,
        Self::Files,
        Self::Marks,
        Self::View,
        Self::Tabs,
        Self::Panes,
        Self::Search,
        Self::Glint,
        Self::Preview,
        Self::Comparison,
    ];

    /// Its title.
    #[must_use]
    pub fn name(self) -> SharedString {
        i18n::translate(match self {
            // For translators: the title of a list of commands, such as Back and Up one folder.
            Self::Going => english!("Going to folders"),
            Self::Files => english!("Files"),
            Self::Marks => english!("Labels, tags and comments"),
            Self::View => english!("View"),
            Self::Tabs => english!("Tabs and windows"),
            Self::Panes => english!("Panes"),
            Self::Search => english!("Search"),
            Self::Glint => english!("Glint"),
            // For translators: the title of a list of commands that work in the preview of a file.
            Self::Preview => english!("In a preview"),
            Self::Comparison => english!("Compare two files"),
        })
    }
}

/// A command whose keys a person can change.
pub struct Command {
    /// What it is about.
    pub group: Group,
    /// Makes the action that runs it.
    pub action: fn() -> Box<dyn Action>,
    /// What it does, in English.
    does: &'static str,
    /// Which of several it is, for `{n}` in what it does.
    nth: Option<usize>,
}

impl Command {
    /// The name that its keys are saved under.
    #[must_use]
    pub fn name(&self) -> &'static str {
        name_of(&*(self.action)()).unwrap_or_default()
    }

    /// What it does.
    #[must_use]
    pub fn label(&self) -> SharedString {
        match self.nth {
            Some(nth) => i18n::translate_with(self.does, &[("n", nth.to_string())]),
            None => i18n::translate(self.does),
        }
    }

    /// What it does, in English, which people look for in every language.
    #[must_use]
    pub fn in_english(&self) -> String {
        match self.nth {
            Some(nth) => self.does.replace("{n}", &nth.to_string()),
            None => self.does.to_owned(),
        }
    }
}

const fn command(group: Group, action: fn() -> Box<dyn Action>, does: &'static str) -> Command {
    Command {
        group,
        action,
        does,
        nth: None,
    }
}

const fn nth(group: Group, action: fn() -> Box<dyn Action>, does: &'static str, nth: usize) -> Command {
    Command {
        group,
        action,
        does,
        nth: Some(nth),
    }
}

const TAB: &str = english!("Go to tab {n}");
/// Settings has the labels' own names in its place.
const LABEL: &str = english!("Label {n}");

/// Every command whose keys a person can change, in the order in which they are listed. Quick Look's keys for moving
/// around aren't among them.
pub static COMMANDS: &[Command] = &[
    command(Group::Going, || Box::new(actions::Back), english!("Back")),
    command(
        Group::Going,
        || Box::new(actions::BackOrUp),
        english!("Back (with nothing to go back to: up)"),
    ),
    command(Group::Going, || Box::new(actions::Forward), english!("Forward")),
    command(Group::Going, || Box::new(actions::Up), english!("Up one folder")),
    command(
        Group::Going,
        || Box::new(actions::BackDown),
        english!("Back down, toward the folder you came out of"),
    ),
    command(
        Group::Going,
        || Box::new(actions::FocusAddress),
        english!("Type a path"),
    ),
    command(
        Group::Going,
        || Box::new(actions::GoToCopied),
        english!("Go to copied path"),
    ),
    command(
        Group::Going,
        || Box::new(actions::CommandPalette),
        english!("Command palette: folders and commands"),
    ),
    command(
        Group::Going,
        || Box::new(actions::HopMode),
        english!("Hop: letters on everything in sight, type them to jump there"),
    ),
    command(Group::Going, || Box::new(actions::Refresh), english!("Refresh")),
    // Files
    command(Group::Files, || Box::new(actions::OpenItem), english!("Open")),
    command(
        Group::Files,
        || Box::new(actions::OpenArchive),
        english!("Open archive in Glint"),
    ),
    command(
        Group::Files,
        || Box::new(actions::OpenArchiveWithApp),
        english!("Open archive with its app"),
    ),
    command(Group::Files, || Box::new(actions::QuickLook), english!("Quick Look")),
    command(Group::Files, || Box::new(actions::Cut), english!("Cut")),
    command(Group::Files, || Box::new(actions::Copy), english!("Copy")),
    command(Group::Files, || Box::new(actions::Paste), english!("Paste")),
    command(Group::Files, || Box::new(actions::CopyPath), english!("Copy the path")),
    command(Group::Files, || Box::new(actions::Rename), english!("Rename")),
    command(
        Group::Files,
        || Box::new(actions::BatchRename),
        english!("Rename several, with find and replace"),
    ),
    command(
        Group::Files,
        || Box::new(actions::DoTheRest),
        english!("Rename the rest the same way"),
    ),
    command(Group::Files, || Box::new(actions::Delete), english!("Delete")),
    command(
        Group::Files,
        || Box::new(actions::DeletePermanently),
        english!("Delete for good"),
    ),
    command(Group::Files, || Box::new(actions::Undo), english!("Undo")),
    command(Group::Files, || Box::new(actions::Redo), english!("Redo")),
    command(Group::Files, || Box::new(actions::NewFolder), english!("New folder")),
    command(
        Group::Files,
        || Box::new(actions::PutInNewFolder),
        english!("Put the selection in a new folder"),
    ),
    command(
        Group::Files,
        || Box::new(actions::SendToFolder),
        english!("Move or copy to a folder"),
    ),
    command(Group::Files, || Box::new(actions::SelectAll), english!("Select all")),
    command(
        Group::Files,
        || Box::new(actions::Reselect),
        english!("Select what was selected before"),
    ),
    command(
        Group::Files,
        || Box::new(actions::SelectNewest),
        english!("Go to the newest item"),
    ),
    command(
        Group::Files,
        || Box::new(actions::ShowItemMenu),
        english!("The menu of what's selected"),
    ),
    command(Group::Files, || Box::new(actions::Properties), english!("Properties")),
    command(
        Group::Files,
        || Box::new(actions::AddToBasket),
        english!("Add to basket: gather the selection to move, copy, zip or rename together"),
    ),
    command(
        Group::Files,
        || Box::new(actions::ToggleBasket),
        english!("Basket: open or close its drawer"),
    ),
    command(
        Group::Files,
        || Box::new(actions::CleanUp),
        english!("Clean up: what can go to free space below this folder"),
    ),
    command(
        Group::Files,
        || Box::new(actions::ToggleTimeMachine),
        english!("Time Machine scrubber"),
    ),
    command(
        Group::Files,
        || Box::new(actions::ShowHistory { query: String::new() }),
        english!("Moved and deleted: where did a file go?"),
    ),
    // Marks
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 0 }),
        LABEL,
        1,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 1 }),
        LABEL,
        2,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 2 }),
        LABEL,
        3,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 3 }),
        LABEL,
        4,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 4 }),
        LABEL,
        5,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 5 }),
        LABEL,
        6,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 6 }),
        LABEL,
        7,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 7 }),
        LABEL,
        8,
    ),
    nth(
        Group::Marks,
        || Box::new(actions::LabelSelection { index: 8 }),
        LABEL,
        9,
    ),
    command(
        Group::Marks,
        || Box::new(actions::ClearLabel),
        english!("Take the label off what's selected"),
    ),
    command(
        Group::Marks,
        || Box::new(actions::EditTags),
        english!("Edit the tags of what's selected"),
    ),
    command(
        Group::Marks,
        || Box::new(actions::EditComment),
        english!("Edit the comment of what's selected"),
    ),
    // View
    command(Group::View, || Box::new(actions::ListView), english!("Show as a list")),
    command(
        Group::View,
        || Box::new(actions::GridView),
        english!("Show as a grid, with thumbnails"),
    ),
    command(
        Group::View,
        || Box::new(actions::PhotosView),
        english!("Show as photos, each picture and video in its own shape"),
    ),
    command(
        Group::View,
        || Box::new(actions::ColumnsView),
        english!("Show in columns"),
    ),
    command(
        Group::View,
        || Box::new(actions::ChooseColumns),
        english!("Choose the list's columns…"),
    ),
    command(
        Group::View,
        || Box::new(actions::GridLarger),
        english!("Zoom in: larger tiles"),
    ),
    command(
        Group::View,
        || Box::new(actions::GridSmaller),
        english!("Zoom out: smaller tiles"),
    ),
    command(
        Group::View,
        || Box::new(actions::GridReset),
        english!("Grid: the usual size"),
    ),
    command(
        Group::View,
        || Box::new(actions::TogglePreview),
        english!("Preview pane"),
    ),
    command(
        Group::View,
        || Box::new(actions::MovePreview),
        english!("Move the preview to the sidebar, or back"),
    ),
    command(
        Group::View,
        || Box::new(actions::ToggleSidebar),
        // For translators: a collapsed sidebar is a strip of icons, and is as wide as before while the pointer is on it.
        english!("Collapse or expand the sidebar"),
    ),
    command(
        Group::View,
        || Box::new(actions::ToggleHidden),
        english!("Hidden items"),
    ),
    command(
        Group::View,
        || Box::new(actions::FlatView),
        english!("Flat view: every file in this folder and its subfolders as one list"),
    ),
    command(
        Group::View,
        || Box::new(actions::FreezeOrder),
        english!("Freeze order: keep this folder's list where it is while files change, or sort it again"),
    ),
    command(
        Group::View,
        || Box::new(actions::FoldGroup),
        english!("Collapse or expand this group"),
    ),
    command(
        Group::View,
        || Box::new(actions::FoldAllGroups),
        english!("Collapse all groups"),
    ),
    command(
        Group::View,
        || Box::new(actions::UnfoldAllGroups),
        english!("Expand all groups"),
    ),
    command(Group::View, || Box::new(actions::DiskUsage), english!("Disk usage")),
    // Tabs and windows
    command(Group::Tabs, || Box::new(actions::NewTab), english!("New tab")),
    command(
        Group::Tabs,
        || Box::new(actions::OpenInNewTab),
        english!("Open in a new tab"),
    ),
    command(Group::Tabs, || Box::new(actions::CloseTab), english!("Close tab")),
    command(
        Group::Tabs,
        || Box::new(actions::ReopenClosedTab),
        english!("Reopen closed tab"),
    ),
    command(Group::Tabs, || Box::new(actions::NextTab), english!("Next tab")),
    command(Group::Tabs, || Box::new(actions::PreviousTab), english!("Previous tab")),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 0 }), TAB, 1),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 1 }), TAB, 2),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 2 }), TAB, 3),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 3 }), TAB, 4),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 4 }), TAB, 5),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 5 }), TAB, 6),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 6 }), TAB, 7),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 7 }), TAB, 8),
    nth(Group::Tabs, || Box::new(actions::GoToTab { index: 8 }), TAB, 9),
    command(
        Group::Tabs,
        || Box::new(actions::NewWindow),
        english!("New window on the folder shown"),
    ),
    // Panes
    command(Group::Panes, || Box::new(actions::DualPane), english!("Two panes")),
    command(
        Group::Panes,
        || Box::new(actions::OtherPane),
        english!("Switch to the other pane"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::GoToPane { side: Side::Start }),
        english!("The pane to the left"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::GoToPane { side: Side::End }),
        english!("The pane to the right"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::GoToPane { side: Side::Top }),
        english!("The pane above"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::GoToPane { side: Side::Bottom }),
        english!("The pane below"),
    ),
    command(Group::Panes, || Box::new(actions::SwapPanes), english!("Swap panes")),
    command(
        Group::Panes,
        || Box::new(actions::ShowInOtherPane),
        english!("Show this folder in the other pane"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::OtherPaneHere),
        english!("Open the other pane's folder here"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::MovePane { side: Side::Start }),
        english!("Move the pane to the left"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::MovePane { side: Side::End }),
        english!("Move the pane to the right"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::MovePane { side: Side::Top }),
        english!("Move the pane up"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::MovePane { side: Side::Bottom }),
        english!("Move the pane down"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::ZoomPane),
        english!("Zoom this pane, or put it back"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::ArrangePanes),
        english!("Arrange the panes another way"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::CompareFiles),
        english!("Compare two selected files (or one in each pane)"),
    ),
    command(
        Group::Panes,
        || Box::new(actions::ComparePanes),
        english!("Compare the panes"),
    ),
    // Search
    command(
        Group::Search,
        || Box::new(actions::SearchHere),
        english!("Search this folder and its subfolders: names, and inside the files"),
    ),
    command(
        Group::Search,
        || Box::new(actions::TextMatchCase),
        english!("Match case, inside files"),
    ),
    command(
        Group::Search,
        || Box::new(actions::TextWholeWord),
        english!("Whole words, inside files"),
    ),
    command(
        Group::Search,
        || Box::new(actions::TextRegex),
        english!("Regular expression, inside files"),
    ),
    // Glint
    command(Group::Glint, || Box::new(actions::OpenSettings), english!("Settings")),
    command(
        Group::Glint,
        || Box::new(actions::ShowShortcuts),
        english!("Keyboard shortcuts"),
    ),
    command(Group::Glint, || Box::new(actions::OpenThemes), english!("Themes")),
    command(Group::Glint, || Box::new(actions::OpenStudio), english!("Theme Studio")),
    command(
        Group::Glint,
        || Box::new(actions::OpenPlugins),
        english!("Plugin marketplace"),
    ),
    command(
        Group::Glint,
        || Box::new(actions::MakePlugin),
        english!("Make a plugin"),
    ),
    command(
        Group::Glint,
        || Box::new(actions::EditSidebar),
        english!("Edit sidebar"),
    ),
    command(
        Group::Glint,
        || Box::new(actions::AddExplorersPins),
        english!("Add File Explorer's pins"),
    ),
    // Previews
    command(
        Group::Preview,
        || Box::new(actions::FindInPreview),
        english!("Find in what's previewed"),
    ),
    command(
        Group::Preview,
        || Box::new(actions::GoToLine),
        english!("Go to a line, a page or an offset"),
    ),
    // Two files
    command(
        Group::Comparison,
        || Box::new(actions::ComparePreviousChange),
        english!("The previous change"),
    ),
    command(
        Group::Comparison,
        || Box::new(actions::CompareNextChange),
        english!("The next change"),
    ),
    command(
        Group::Comparison,
        || Box::new(actions::CompareFind),
        english!("Find text in both"),
    ),
];

/// The command whose keys are saved under `name`.
#[must_use]
pub fn named(name: &str) -> Option<&'static Command> {
    static NAMED: LazyLock<HashMap<&'static str, &'static Command>> =
        LazyLock::new(|| COMMANDS.iter().map(|command| (command.name(), command)).collect());
    NAMED.get(name).copied()
}

/// The name of the command that `action` runs, which its keys are saved under and so has to stay as it is: the action's
/// own, with the number or the side for one of several. None for one that isn't Glint's, and for the history of a folder,
/// which is a menu's.
pub(super) fn name_of(action: &dyn Action) -> Option<&'static str> {
    const TABS: [&str; 9] = [
        "GoToTab1", "GoToTab2", "GoToTab3", "GoToTab4", "GoToTab5", "GoToTab6", "GoToTab7", "GoToTab8", "GoToTab9",
    ];
    const LABELS: [&str; 9] = [
        "Label1", "Label2", "Label3", "Label4", "Label5", "Label6", "Label7", "Label8", "Label9",
    ];
    let any = action.as_any();
    if let Some(tab) = any.downcast_ref::<actions::GoToTab>() {
        return TABS.get(tab.index).copied();
    }
    if let Some(label) = any.downcast_ref::<actions::LabelSelection>() {
        return LABELS.get(label.index).copied();
    }
    if let Some(pane) = any.downcast_ref::<actions::GoToPane>() {
        return Some(match pane.side {
            Side::Start => "GoToPaneLeft",
            Side::End => "GoToPaneRight",
            Side::Top => "GoToPaneUp",
            Side::Bottom => "GoToPaneDown",
        });
    }
    if let Some(pane) = any.downcast_ref::<actions::MovePane>() {
        return Some(match pane.side {
            Side::Start => "MovePaneLeft",
            Side::End => "MovePaneRight",
            Side::Top => "MovePaneUp",
            Side::Bottom => "MovePaneDown",
        });
    }
    // Tab, which only the files have for the other pane, is one of the command's keys.
    if any.is::<actions::OtherPaneFromFiles>() {
        return Some("OtherPane");
    }
    if any
        .downcast_ref::<actions::ShowHistory>()
        .is_some_and(|history| !history.query.is_empty())
    {
        return None;
    }
    action.name().strip_prefix("glint::")
}
