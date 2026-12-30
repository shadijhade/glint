//! The rows of an item's More menu, and the rows that end the menu.

use super::{
    Command, Entry, Facts, IconName, MenuEvent, Node, Task, can_backdrop, closed_note, is_archive_file, is_browsable,
    is_recycled, keeper_note, marks_menu, on_a_drive, open_in_menu, path_text, quick, read_only_note, separator, t,
    windows_menu_row,
};
use crate::components::menus::kinds::windows_reads;
use crate::components::menus::{NoCleanup, why_not_clean_up};
use glint_core::shellmenu::Subject;
use glint_model::aware::Algo;
use glint_model::location::Location;

impl Facts<'_> {
    /// The first rows of More: what belongs to this kind of item, and where to see it.
    pub(super) fn more_file_rows(&self, more: &mut Vec<Option<Node>>) {
        self.more_open_rows(more);
        self.more_show_rows(more);
        more.push(Some(separator()));
    }

    /// What isn't one of the first rows for this kind of item, but is still its own: a new tab, Open with, looking
    /// inside a zip, and extracting.
    fn more_open_rows(&self, more: &mut Vec<Option<Node>>) {
        let Facts {
            targets,
            one,
            closed,
            fixed,
            ref archived,
            archive_file,
            ..
        } = *self;
        if let Some(e) = archive_file.filter(|_| !closed) {
            more.push(Some(
                Entry::task(
                    t!("Open in new tab"),
                    IconName::SquarePlus,
                    Task::OpenInNewTabs(vec![Location::from_path(&e.path)]),
                )
                .hint_of(Command::OpenInNewTab)
                .node(),
            ));
            more.push(Some(
                if archived.is_some() {
                    Entry::ask(
                        t!("Open with…"),
                        IconName::AppWindow,
                        MenuEvent::OpenWithPicker { path: e.path.clone() },
                    )
                } else {
                    Entry::task(t!("Open with…"), IconName::AppWindow, Task::OpenWith(e.path.clone()))
                }
                .node(),
            ));
        }
        // A .docx or .jar is a zip too: Enter opens it in its app, this looks inside.
        if let Some(e) = one.filter(|e| is_browsable(e) && !closed) {
            more.push(Some(
                Entry::task(
                    t!("Open as archive"),
                    IconName::FileArchive,
                    Task::Navigate(Location::from_path(&e.path)),
                )
                .node(),
            ));
        }
        if let Some(e) = one.filter(|e| is_browsable(e) && !is_archive_file(e) && !fixed) {
            more.push(Some(
                Entry::ask(
                    t!("Extract here"),
                    IconName::ArchiveRestore,
                    MenuEvent::ExtractHere { path: e.path.clone() },
                )
                .node(),
            ));
        }
        if let Some(e) = one.filter(|e| windows_reads(e)) {
            more.push(Some(
                Entry::ask(
                    t!("Copy picture"),
                    IconName::Copy,
                    MenuEvent::CopyPicture { path: e.path.clone() },
                )
                .node(),
            ));
        }
        // A picture, or several that take turns, behind Glint's own window. Asked for rarely, so here and not
        // beside the desktop's; a folder of pictures is chosen in Settings.
        if !targets.is_empty() && targets.iter().all(can_backdrop) {
            more.push(Some(
                Entry::ask(
                    if targets.len() > 1 {
                        t!("Set as Glint's wallpapers")
                    } else {
                        t!("Set as Glint's wallpaper")
                    },
                    IconName::Images,
                    MenuEvent::SetOwnWallpaper {
                        paths: self.target_paths(),
                    },
                )
                .node(),
            ));
        }
    }

    /// Where to see the item: Quick Look, a new window, File Explorer and its earlier versions.
    fn more_show_rows(&self, more: &mut Vec<Option<Node>>) {
        let Facts {
            one,
            closed,
            ref archived,
            folder_one,
            ..
        } = *self;
        if folder_one.is_some() {
            more.push(Some(
                Entry::command(t!("Quick Look"), IconName::Eye, Command::QuickLook).node(),
            ));
        }
        if let Some(e) = folder_one.filter(|e| archived.is_none() && !closed && !is_recycled(e)) {
            more.push(Some(
                Entry::ask(
                    t!("Open in new window"),
                    IconName::AppWindow,
                    MenuEvent::OpenInNewWindow {
                        folder: Location::from_path(e.path.clone()),
                    },
                )
                .node(),
            ));
        }
        more.push(Some(
            match &archived {
                Some(archive) => Entry::ask(
                    t!("Show the archive in File Explorer"),
                    IconName::FolderSearch,
                    MenuEvent::RevealArchive {
                        archive: archive.outer.clone(),
                    },
                ),
                None => Entry::ask(
                    t!("Show in File Explorer"),
                    IconName::FolderSearch,
                    MenuEvent::RevealInFileExplorer {
                        paths: self.target_paths(),
                    },
                ),
            }
            .node(),
        ));
        // As File Explorer's Previous Versions: what Windows' restore points and backups kept of it.
        if let Some(e) = one.filter(|e| !closed && archived.is_none() && on_a_drive(&e.path)) {
            more.push(Some(
                Entry::ask(
                    t!("Previous versions…"),
                    IconName::ArchiveRestore,
                    MenuEvent::PreviousVersions { path: path_text(e) },
                )
                .node(),
            ));
        }
        if !self.opens_a_copy() {
            more.push(Some(self.slashed_paths_row()));
        }
    }

    /// Copies the paths as Git, a source file and most settings files want them.
    fn slashed_paths_row(&self) -> Node {
        let paths: Vec<String> = self
            .targets
            .iter()
            .map(|entry| path_text(entry).replace('\\', "/"))
            .collect();
        let label = if paths.len() == 1 {
            t!("Copy path with forward slashes")
        } else {
            t!("Copy paths with forward slashes")
        };
        let task = Task::CopyText {
            paths: paths.len(),
            text: paths.join("\r\n"),
        };
        Entry::task(label, IconName::ClipboardCopy, task).node()
    }

    /// The rest of More: open in, marks, rename, search and the inspect tools.
    pub(super) fn more_tool_rows(&self, more: &mut Vec<Option<Node>>) {
        let Facts {
            c,
            targets,
            one,
            ref paths,
            kept,
            folder_one,
            ..
        } = *self;
        let in_reach = self.in_reach();
        let changes = !kept && in_reach;
        if let Some(e) = one.filter(|_| in_reach && !c.data.openers.is_empty()) {
            more.push(Some(open_in_menu(&e.path, &c.data)));
        }
        if changes {
            more.push(Some(marks_menu(paths, &c.data)));
        }
        if one.is_some() && !c.find && changes {
            more.push(Some(
                Entry::ask(
                    t!("Rename items in this folder…"),
                    IconName::PenLine,
                    MenuEvent::BatchRenameFolder,
                )
                .hint_of(Command::BatchRename)
                .node(),
            ));
        }
        if one.is_some() && changes {
            more.push(quick::rename_as_menu(targets, &c.data));
        }
        if one.is_some() {
            more.push(self.new_folder_row());
        }
        if let Some(e) = folder_one.filter(|_| in_reach) {
            more.push(Some(
                Entry::ask(
                    t!("Search here"),
                    IconName::Search,
                    MenuEvent::SearchText { folder: path_text(e) },
                )
                .node(),
            ));
            more.push(Some(
                Entry::ask(
                    t!("Disk usage"),
                    IconName::LayoutDashboard,
                    MenuEvent::DiskUsage {
                        folder: Location::from_path(&e.path),
                    },
                )
                .node(),
            ));
        }
        more.push(Some(separator()));
        more.push(Some(Node::menu(
            t!("Inspect & check"),
            IconName::ScanSearch,
            vec![
                one.filter(|e| !e.dir && in_reach).map(|e| {
                    Entry::ask(
                        t!("File X-Ray"),
                        IconName::FingerprintPattern,
                        MenuEvent::XRay { path: path_text(e) },
                    )
                    .node()
                }),
                // A checksum file (`.sha256`, `SHA256SUMS`): the files it lists are checked against it.
                one.filter(|e| !e.dir && in_reach && Algo::of_sums_file(&e.name).is_some())
                    .map(|e| {
                        Entry::ask(
                            t!("Check files in this folder"),
                            IconName::FileCheck,
                            MenuEvent::CheckSums { path: path_text(e) },
                        )
                        .node()
                    }),
                folder_one.filter(|_| in_reach).map(|e| {
                    Entry::ask(
                        t!("Recent changes"),
                        IconName::FileClock,
                        MenuEvent::Timeline { folder: path_text(e) },
                    )
                    .node()
                }),
            ],
        )));
        // Clean up… goes for a folder on a disk, and is greyed with the reason for one it doesn't look in (inside
        // an archive, a folder Windows keeps closed, Windows' own folder).
        if let Some(e) = folder_one {
            let place = Location::from_path(&e.path);
            let why = why_not_clean_up(&place, self.archived.is_some(), self.closed, self.fixed);
            more.push(Some(
                Entry::ask(
                    t!("Clean up…"),
                    IconName::BrushCleaning,
                    MenuEvent::Cleanup { folder: path_text(e) },
                )
                .disabled_because(why.is_some(), why.map(NoCleanup::reason).as_ref())
                .node(),
            ));
        }
    }

    /// The end of the menu: Properties, Windows' own menu and the note on why things are greyed out.
    pub(super) fn end_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            ref archived,
            closed,
            keeper,
            ..
        } = *self;
        if archived.is_none() {
            m.push(Some(
                Entry::command(t!("Properties"), IconName::Info, Command::Properties).node(),
            ));
        }
        if self.in_shell_menu() {
            m.push(Some(windows_menu_row(Subject::chosen(self.target_paths()))));
        }
        if archived.is_some() {
            m.push(Some(read_only_note(self.c.adds_files)));
        }
        if closed {
            m.push(Some(closed_note()));
        }
        if let Some(keeper) = keeper {
            m.push(Some(keeper_note(keeper)));
        }
    }
}
