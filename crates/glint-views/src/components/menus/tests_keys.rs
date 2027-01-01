//! The tests' names for menu rows: a stable key for what each row does, whatever its label says, and the keys of a
//! menu's rows.

use super::event::{CloudPin, CompressFormat, MenuEvent};
use super::spec::{Command, Entry, Node, Run, Task};
use crate::explorer::{JobKind, QuarterTurn};

impl Run {
    /// A stable key for what choosing this does ("do:extract-here"), for the tests to find a row by whatever its
    /// label says. None for a row that does nothing.
    #[must_use]
    pub fn key(&self) -> Option<String> {
        match self {
            Run::Nothing => None,
            Run::Pick(picked) => Some(format!("pick:{picked:?}")),
            Run::Command(command) => Some(command_key(*command).to_string()),
            Run::Do(task) => Some(task_key(task)),
            Run::Ask(event) => event_key(event),
            Run::Toggle(switch) => Some(format!("toggle:{switch:?}")),
        }
    }
}

fn command_key(command: Command) -> &'static str {
    match command {
        Command::Open => "cmd:open",
        Command::OpenInNewTab => "cmd:open-in-new-tab",
        Command::QuickLook => "cmd:quick-look",
        Command::Rename => "cmd:rename",
        Command::BatchRename => "cmd:batch-rename",
        Command::Cut => "cmd:cut",
        Command::Copy => "cmd:copy",
        Command::Paste => "cmd:paste",
        Command::CopyPath => "cmd:copy-path",
        Command::Delete => "cmd:delete",
        Command::Undo => "cmd:undo",
        Command::Redo => "cmd:redo",
        Command::SelectAll => "cmd:select-all",
        Command::Reselect => "cmd:reselect",
        Command::Refresh => "cmd:refresh",
        Command::NewFolder => "cmd:new-folder",
        Command::Properties => "cmd:properties",
        Command::CompareFiles => "cmd:compare-files",
        Command::SendToFolder => "cmd:send-to-folder",
        Command::ListView => "cmd:list-view",
        Command::GridView => "cmd:grid-view",
        Command::PhotosView => "cmd:photos-view",
        Command::ColumnsView => "cmd:columns-view",
        Command::ToggleHidden => "cmd:toggle-hidden",
        Command::TogglePreview => "cmd:toggle-preview",
        Command::DiskUsage => "cmd:disk-usage",
        Command::GridLarger => "cmd:grid-larger",
        Command::GridSmaller => "cmd:grid-smaller",
    }
}

fn task_key(task: &Task) -> String {
    let key = match task {
        Task::Navigate(_) => "task:navigate",
        Task::OpenInNewTabs(_) => "task:open-in-new-tabs",
        Task::OpenInOtherPane { .. } => "task:open-in-other-pane",
        Task::OpenSideBySide { .. } => "task:open-side-by-side",
        Task::CopyText { .. } => "task:copy-text",
        Task::TogglePin(_) => "task:toggle-pin",
        Task::PinItems { .. } => "task:pin-items",
        Task::NamePin(_) => "task:name-pin",
        Task::MovePin { .. } => "task:move-pin",
        Task::PutPin { .. } => "task:put-pin",
        Task::HideInSidebar(_) => "task:hide-in-sidebar",
        Task::RefreshDrives => "task:refresh-drives",
        Task::Eject { .. } => "task:eject",
        Task::GetAccess(_) => "task:get-access",
        Task::WindowsMenu(_) => "task:windows-menu",
        Task::NewFile(_) => "task:new-file",
        Task::OpenTerminal(_) => "task:open-terminal",
        Task::OpenWith(_) => "task:open-with",
        Task::RunAsAdmin(_) => "task:run-as-admin",
        Task::ShowProperties(_) => "task:show-properties",
        Task::OpenIn { opener, .. } => return format!("task:open-in:{opener}"),
        Task::OpenInFileExplorer(_) => "task:open-in-file-explorer",
        Task::OpenExtracted(_) => "do:open-extracted",
        Task::SortBy(key) => return format!("task:sort-by:{}", format!("{key:?}").to_lowercase()),
        Task::SortOrder { desc } => {
            if *desc {
                "task:sort-descending"
            } else {
                "task:sort-ascending"
            }
        }
        Task::FoldersAt(at) => return format!("task:folders-at:{}", format!("{at:?}").to_lowercase()),
        Task::GroupBy(by) => return format!("task:group-by:{}", format!("{by:?}").to_lowercase()),
        Task::TileSize(size) => return format!("task:tile-size:{}", size.as_str()),
    };
    key.to_string()
}

fn event_key(event: &MenuEvent) -> Option<String> {
    let key = match event {
        // The basket's own rows are the dock's, not something the menus suggest.
        MenuEvent::BasketAdd { .. }
        | MenuEvent::BasketMove
        | MenuEvent::BasketCopy
        | MenuEvent::BasketZip
        | MenuEvent::BasketRename
        | MenuEvent::BasketEmpty
        | MenuEvent::BasketRemove { .. } => return None,
        MenuEvent::Restore { .. } => "do:restore",
        MenuEvent::EmptyRecycleBin => "do:empty-recycle-bin",
        MenuEvent::PasteInto { .. } => "do:paste-into",
        MenuEvent::PasteIntoEach { .. } => "do:paste-into-each",
        MenuEvent::PasteQueued { .. } => "do:paste-queued",
        MenuEvent::PasteAsLink { .. } => "do:paste-as-link",
        MenuEvent::ExtractHere { .. } => "do:extract-here",
        MenuEvent::Mount { .. } => "do:mount",
        MenuEvent::OpenWithItsApp { .. } => "do:open-with-its-app",
        MenuEvent::OpenWithEditor { .. } => "do:open-with-editor",
        MenuEvent::OpenWithPicker { .. } => "do:open-with-picker",
        MenuEvent::PreviousVersions { .. } => "do:previous-versions",
        MenuEvent::OpenInNewWindow { .. } => "do:open-in-new-window",
        MenuEvent::OpenFileLocation { .. } => "do:open-file-location",
        MenuEvent::ForgetRecent { .. } => "do:forget-recent",
        MenuEvent::RevealInFileExplorer { .. } => "do:reveal-in-file-explorer",
        MenuEvent::RevealArchive { .. } => "do:reveal-archive",
        MenuEvent::SearchText { .. } => "do:search-text",
        MenuEvent::CopyToOtherPane { kind, .. } => match kind {
            JobKind::Move => "do:move-other",
            JobKind::Copy => "do:copy-other",
        },
        MenuEvent::Compare { .. } => "do:compare",
        MenuEvent::EditTags { .. } => "do:edit-tags",
        MenuEvent::SetLabel { .. } => "do:label",
        MenuEvent::EditComment { .. } => "do:comment",
        MenuEvent::CopyMarks { .. } => "do:copy-marks",
        MenuEvent::PasteMarks { .. } => "do:paste-marks",
        MenuEvent::ClearMarks { .. } => "do:clear-marks",
        MenuEvent::ImportMarks { .. } => "do:import-marks",
        MenuEvent::ExportMarks { .. } => "do:export-marks",
        MenuEvent::CheckSums { .. } => "do:check-sums",
        MenuEvent::FolderIcon { .. } => "do:folder-icon",
        MenuEvent::FolderSizes => "do:folder-sizes",
        MenuEvent::DiskUsage { .. } => "do:disk-usage",
        MenuEvent::NewTextDocument => "do:new-text-document",
        MenuEvent::NewOfKind { ext } => return Some(format!("do:new:{}", ext.to_lowercase())),
        MenuEvent::BatchRenameFolder => "do:batch-rename-folder",
        MenuEvent::RenameAs { pattern, .. } => return Some(format!("do:rename-as:{pattern}")),
        MenuEvent::NewFolderNamed { name } => return Some(format!("do:new-folder:{name}")),
        MenuEvent::PutInNewFolder { .. } => "do:put-in-new-folder",
        MenuEvent::TakeOut { .. } => "do:take-out",
        MenuEvent::EditQuickNames => "do:edit-quick-names",
        MenuEvent::EditMenuRows => "do:edit-menu-rows",
        MenuEvent::Compress { format, .. } => match format {
            CompressFormat::Zip => "do:compress:zip",
            CompressFormat::SevenZ => "do:compress:7z",
            CompressFormat::TarZst => "do:compress:tar-zst",
        },
        MenuEvent::CompressWithPassword { .. } => "do:compress-with-password",
        MenuEvent::SetWallpaper { .. } => "do:set-wallpaper",
        MenuEvent::SetOwnWallpaper { .. } => "do:set-own-wallpaper",
        MenuEvent::Rotate { turn, .. } => match turn {
            QuarterTurn::Clockwise => "do:rotate:right",
            QuarterTurn::Counterclockwise => "do:rotate:left",
        },
        MenuEvent::CloudPin { state, .. } => match state {
            CloudPin::Keep => "do:cloud:keep",
            CloudPin::Free => "do:cloud:free",
            CloudPin::Auto => "do:cloud:auto",
        },
        MenuEvent::XRay { .. } => "do:x-ray",
        MenuEvent::Timeline { .. } => "do:timeline",
        MenuEvent::OpenTimeMachine { .. } => "do:time-machine",
        MenuEvent::History { .. } => "do:history",
        MenuEvent::Cleanup { .. } => "do:cleanup",
        MenuEvent::Share { .. } => "do:share",
        MenuEvent::EditConnection { .. } => "do:edit-connection",
        MenuEvent::RemoveConnection { .. } => "do:remove-connection",
        MenuEvent::Unblock { .. } => "do:unblock",
        MenuEvent::CopyPicture { .. } => "do:copy-picture",
        MenuEvent::CopyTextIn { .. } => "do:copy-text-in",
        MenuEvent::ChooseSendTo { kind, .. } => match kind {
            JobKind::Move => "do:move-to-choose",
            JobKind::Copy => "do:copy-to-choose",
        },
        MenuEvent::CustomCommand { id, .. } => return Some(format!("do:custom:{id}")),
        MenuEvent::PluginCommand { plugin, label, .. } => return Some(format!("do:plugin:{plugin}:{label}")),
    };
    Some(key.to_string())
}

/// What `walk` tells its caller about each row: the labels of the submenus it is in (outermost first; none for a
/// top-level row or a strip button) and the row. It answers whether to go on.
type Found<'a, 'f> = &'f mut dyn FnMut(&[&'a str], &'a Entry) -> bool;

/// Calls `found` for every row that can be chosen, in the menu's order. A disabled row, and a disabled
/// submenu with everything in it, is skipped. Returns false once `found` has said to stop.
fn walk<'a>(nodes: &'a [Node], menus: &mut Vec<&'a str>, found: Found<'a, '_>) -> bool {
    for node in nodes {
        match node {
            Node::Item(entry) => {
                if !entry.disabled && !found(menus, entry) {
                    return false;
                }
            }
            Node::Strip(entries) => {
                for entry in entries {
                    if !entry.disabled && !found(menus, entry) {
                        return false;
                    }
                }
            }
            Node::Menu {
                label,
                disabled: false,
                items,
                ..
            } => {
                menus.push(label.as_ref());
                let go_on = walk(items, menus, found);
                menus.pop();
                if !go_on {
                    return false;
                }
            }
            // The labels' dots are not rows Suggested copies.
            Node::Menu { .. } | Node::Head(_) | Node::Heading(_) | Node::Separator | Node::Swatches(_) => {}
        }
    }
    true
}

/// The key of every row of `nodes` that can be chosen, in the menu's order, each once.
pub(super) fn keys(nodes: &[Node]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    walk(nodes, &mut Vec::new(), &mut |_, entry| {
        if let Some(key) = entry.run.key()
            && !all.contains(&key)
        {
            all.push(key);
        }
        true
    });
    all
}

/// How many rows a menu's top level has: rows and submenus (not the strip's buttons, headings or lines).
pub(super) fn top_rows(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .filter(|node| matches!(node, Node::Item(_) | Node::Menu { .. }))
        .count()
}
