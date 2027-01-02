//! The rows of an item's menu above More: the quick strip, Open, the kind's own rows, Organize and Compress.

use super::{Cloud, Facts, entry_node, is_program, path_text};
use crate::components::menus::folder::why_find;
use crate::components::menus::kinds::{can_rotate, can_wallpaper, is_picture_file, on_disk, windows_reads};
use crate::components::menus::parts::Parts;
use crate::components::menus::spec::{Command, Entry, Node, Run, Switch, Task, separator, when};
use crate::components::menus::{CloudPin, CompressFormat, MenuData, MenuEvent, custom, plugins, quick, send_to};
use crate::components::sidebar::pins::MOST_AT_ONCE;
use crate::explorer::{JobKind, QuarterTurn, is_disk_image};
use crate::kit::prelude::*;
use crate::{actions, drops, notices, t};
use glint_model::entries::{FileEntry, is_archive_file, is_recycled};
use glint_model::format::plural_sentence;
use glint_model::location::Location;
use glint_model::menu_rows::{MenuHeading, MenuRow as Row};
use glint_model::paths::{is_gallery, is_recent, is_recycle_bin};
use glint_model::store::{ArchiveSettings, PinKind};
use glint_model::text::shortened;
use std::borrow::Cow;
use std::cell::LazyCell;
use std::path::PathBuf;
use std::sync::Arc;

impl Facts<'_> {
    /// The quick-action strip: Cut, Copy, Rename, Copy path, Share, Pin and Delete.
    pub(super) fn quick_strip(&self) -> Vec<Entry> {
        let Facts {
            targets,
            one,
            ref paths,
            n,
            fixed,
            ref why_fixed,
            kept,
            ref why_kept,
            ..
        } = *self;
        let pinned = self.pinned();
        let mut strip: Vec<Entry> = vec![
            Entry::command(t!("Cut"), IconName::Scissors, Command::Cut).disabled_because(kept, why_kept.as_ref()),
            Entry::command(t!("Copy"), IconName::Copy, Command::Copy),
        ];
        if let Some(e) = one.filter(|e| e.dir) {
            let takes_files = !fixed || (self.archived.is_some() && self.c.adds_files);
            strip.push(
                Entry::ask(
                    t!("Paste into folder"),
                    IconName::ClipboardPaste,
                    MenuEvent::PasteInto { folder: e.path.clone() },
                )
                .disabled_because(!takes_files, why_fixed.as_ref()),
            );
        } else if n > 1 && targets.iter().all(|e| e.dir) {
            let folders = targets.iter().map(|e| e.path.clone()).collect();
            strip.push(
                Entry::ask(
                    t!("Paste into each selected folder"),
                    IconName::ClipboardPaste,
                    MenuEvent::PasteIntoEach { folders },
                )
                .disabled_because(fixed, why_fixed.as_ref()),
            );
        }
        strip.push(if one.is_some() {
            let rename = Entry::command(t!("Rename"), IconName::PenLine, Command::Rename);
            rename.disabled_because(kept, why_kept.as_ref())
        } else {
            let why = why_kept.clone().or_else(|| self.device.map(notices::not_on));
            rename_many(n).disabled_because(why.is_some(), why.as_ref())
        });
        strip.push(Entry::command(
            if n == 1 { t!("Copy path") } else { t!("Copy paths") },
            IconName::ClipboardCopy,
            Command::CopyPath,
        ));
        // Windows' Share takes files, not folders.
        if self.in_reach() && targets.iter().all(|e| !e.dir) {
            strip.push(Entry::ask(
                t!("Share…"),
                IconName::Share2,
                MenuEvent::Share { paths: paths.clone() },
            ));
        }
        // A folder in an archive can be pinned as well; a file there is nothing that opens from the sidebar.
        if n <= MOST_AT_ONCE && targets.iter().all(|e| e.dir || on_disk(e)) {
            let kind = |e: &FileEntry| if e.dir { PinKind::Folder } else { PinKind::File };
            strip.push(
                Entry::task(
                    if pinned {
                        t!("Unpin from sidebar")
                    } else {
                        t!("Pin to sidebar")
                    },
                    if pinned { IconName::PinOff } else { IconName::Pin },
                    Task::PinItems {
                        items: targets
                            .iter()
                            .map(|e| (Location::from_path(&e.path), kind(e)))
                            .collect(),
                        pin: !pinned,
                    },
                )
                .active(pinned),
            );
        }
        strip.push(
            Entry::command(t!("Delete"), IconName::Trash, Command::Delete)
                .danger(!kept)
                .disabled_because(kept, why_kept.as_ref()),
        );
        strip
    }

    /// The rows the menu leads with: Open, where the item is, archives and folders in tabs.
    pub(super) fn lead_open_rows(&self, m: &mut Parts) {
        let Facts {
            c,
            one,
            ref paths,
            n,
            ref folders,
            ..
        } = *self;
        let browses = self.browses();
        m.row(
            Row::Open,
            Entry::command(
                if let Some(app) = self.opens_in() {
                    t!("Open in {app}", app = isolate(app.to_string()))
                } else if browses || n == 1 {
                    t!("Open")
                } else {
                    plural_sentence(n, "Open {n} item", "Open {n} items", &[]).into()
                },
                if browses {
                    if one.is_some_and(|e| e.dir) {
                        IconName::FolderOpen
                    } else {
                        IconName::FileArchive
                    }
                } else {
                    IconName::ExternalLink
                },
                Command::Open,
            )
            .node(),
        );
        // Search results, Recent and the Gallery show files from everywhere: the way to the folder is next to Open.
        if let Some(e) = one.filter(|_| c.find || is_recent(&c.folder) || is_gallery(&c.folder)) {
            m.row(
                Row::FileLocation,
                Entry::ask(
                    t!("Open file location"),
                    IconName::FolderInput,
                    MenuEvent::OpenFileLocation { path: e.path.clone() },
                )
                .node(),
            );
        }
        if is_recent(&c.folder) && !c.find {
            m.row(
                Row::ForgetRecent,
                Entry::ask(
                    t!("Remove from Recent"),
                    IconName::ClockArrowLeft,
                    MenuEvent::ForgetRecent { paths: paths.clone() },
                )
                .node(),
            );
        }
        self.archive_rows(m);
        // Several folders open in tabs; one folder in a tab, beside this pane, or in a terminal.
        if one.is_none() && !folders.is_empty() {
            m.row(
                Row::NewTab,
                Entry::task(
                    if folders.len() > 1 {
                        plural_sentence(
                            folders.len(),
                            "Open {n} folder in a new tab",
                            "Open {n} folders in new tabs",
                            &[],
                        )
                        .into()
                    } else {
                        t!("Open in new tab")
                    },
                    IconName::SquarePlus,
                    Task::OpenInNewTabs(folders.iter().map(|f| Location::from_path(&f.path)).collect()),
                )
                .hint_of(Command::OpenInNewTab)
                .node(),
            );
            // As tiles of one tab: as many as there is room to see something in.
            if !self.closed && folders.len() <= drops::MOST_FOLDERS && !folders.iter().any(|f| is_recycled(f)) {
                m.row(Row::SideBySide, self.side_by_side(folders));
            }
        }
    }

    /// Open side by side: the folders are tiled beside the pane the menu is for.
    fn side_by_side(&self, folders: &[&FileEntry]) -> Node {
        Entry::task(
            t!("Open side by side"),
            IconName::Columns2,
            Task::OpenSideBySide {
                paths: folders.iter().map(|f| Location::from_path(&f.path)).collect(),
                from: self.c.pane,
            },
        )
        .node()
    }

    /// What an archive file offers: its extracted folder, extracting it here, and opening it the other way: with its app, or
    /// in Glint where Open hands it to that.
    fn archive_rows(&self, m: &mut Parts) {
        let Facts {
            c,
            fixed,
            closed,
            ref archived,
            archive_file,
            ..
        } = *self;
        // An archive that was extracted before: its folder is a click away, ahead of extracting it again.
        if let Some(folder) = archive_file
            .filter(|_| !fixed)
            .and(c.probed.as_ref())
            .and_then(|probed| probed.extracted.clone().flatten())
        {
            m.row(
                Row::Extracted,
                Entry::task(
                    t!("Open extracted folder"),
                    IconName::FolderOpen,
                    // The probe names the folder it was extracted to as text.
                    Task::OpenExtracted(Location::parse(&folder)),
                )
                .node(),
            );
        }
        if let Some(e) = archive_file.filter(|_| !fixed) {
            m.row(
                Row::Extract,
                Entry::ask(
                    t!("Extract here"),
                    IconName::ArchiveRestore,
                    MenuEvent::ExtractHere { path: e.path.clone() },
                )
                .node(),
            );
        }
        let Some(e) = archive_file.filter(|_| !closed) else {
            return;
        };
        if self.opens_as_folder(e) {
            m.row(
                Row::ItsApp,
                Entry::ask(
                    t!("Open with its app"),
                    IconName::AppWindow,
                    MenuEvent::OpenWithItsApp {
                        path: e.path.clone(),
                        extract_first: archived.is_some(),
                    },
                )
                .key_of(&actions::OpenArchiveWithApp)
                .node(),
            );
        } else {
            // It has the place of the row for the app, as the other way that there is.
            m.row(
                Row::ItsApp,
                Entry::task(
                    // For translators: a row of an archive's menu: it is shown as if it were a folder.
                    t!("Open like a folder"),
                    IconName::FileArchive,
                    Task::Navigate(Location::from_path(&e.path)),
                )
                .key_of(&actions::OpenArchive)
                .node(),
            );
        }
    }

    /// The rows that follow: a folder in a pane or a terminal, a file in an app or the editor, Quick Look.
    pub(super) fn lead_app_rows(&self, m: &mut Parts) {
        let Facts {
            c,
            one,
            closed,
            folder_one,
            ..
        } = *self;
        if let Some(e) = folder_one {
            m.row(
                Row::NewTab,
                Entry::task(
                    t!("Open in new tab"),
                    IconName::SquarePlus,
                    Task::OpenInNewTabs(vec![Location::from_path(&e.path)]),
                )
                .hint_of(Command::OpenInNewTab)
                .node(),
            );
        }
        if let Some(e) = folder_one.filter(|e| !closed && !is_recycled(e)) {
            if c.split {
                m.row(
                    Row::OtherPane,
                    Entry::task(
                        t!("Open in the other pane"),
                        IconName::ArrowRightLeft,
                        Task::OpenInOtherPane {
                            path: Location::from_path(&e.path),
                            from: c.pane,
                        },
                    )
                    .node(),
                );
            }
            if !c.split || c.tiles {
                m.row(Row::SideBySide, self.side_by_side(&[e]));
            }
        }
        if let Some(e) = folder_one.filter(|_| self.in_reach()) {
            m.row(
                Row::Terminal,
                Entry::task(
                    t!("Open in Terminal"),
                    IconName::SquareTerminal,
                    Task::OpenTerminal(Location::from_path(&e.path)),
                )
                .node(),
            );
        }
        // A file: choose the app, or the editor Settings names, then a look at it.
        if let Some(e) = one.filter(|e| !e.dir && !closed && !is_archive_file(e)) {
            let run = if self.opens_a_copy() {
                Entry::ask(
                    t!("Open with…"),
                    IconName::AppWindow,
                    MenuEvent::OpenWithPicker { path: e.path.clone() },
                )
            } else {
                Entry::task(t!("Open with…"), IconName::AppWindow, Task::OpenWith(e.path.clone()))
            };
            m.row(Row::OpenWith, run.node());
        }
        if let Some(e) = one.filter(|e| !e.dir && !closed && !c.editor_name.is_empty()) {
            m.row(
                Row::Editor,
                Entry::ask(
                    t!("Open with {editor}", editor = c.editor_name),
                    IconName::Code,
                    MenuEvent::OpenWithEditor {
                        path: e.path.clone(),
                        editor: c.editor_path.clone(),
                        extract_first: self.opens_a_copy(),
                    },
                )
                .node(),
            );
        }
        if one.is_some_and(|e| !e.dir) {
            m.row(
                Row::QuickLook,
                Entry::command(t!("Quick Look"), IconName::Eye, Command::QuickLook).node(),
            );
        }
    }

    /// The commands the person added and those of plugins, between lines of their own, for items another program can
    /// reach.
    pub(super) fn custom_rows(&self, m: &mut Parts) {
        let MenuData {
            custom: added,
            plugins: found,
            around,
            ..
        } = &self.c.data;
        if (added.is_empty() && found.is_empty()) || !self.targets.iter().all(on_disk) {
            return;
        }
        let menu = custom::menu_of(self.targets);
        let items = LazyCell::new(|| custom::items(self.targets));
        let targets = || Arc::clone(&items);
        let mut rows = custom::rows(added, menu, targets);
        rows.append(plugins::rows(
            found,
            plugins::in_menu_of(menu, self.targets, around),
            targets,
        ));
        // A line with nothing to set apart would stay over a heading.
        if !rows.is_empty() {
            m.line();
            m.append(rows);
            m.line();
        }
    }

    /// What kind of thing it is: a heading and the rows of each kind that applies to the items.
    pub(super) fn kind_sections(&self, sections: &mut Parts) {
        let Facts {
            targets,
            one,
            ref rotatable,
            ..
        } = *self;
        let pic_count = targets
            .iter()
            .filter(|e| is_picture_file(e) || can_rotate(e) || can_wallpaper(e) || windows_reads(e))
            .count();
        let any_picture = pic_count > 0;
        if any_picture {
            let words = if pic_count > 1 { t!("Pictures") } else { t!("Picture") };
            sections.heading(MenuHeading::Picture, words);
            let rotate_paths: Arc<[PathBuf]> = rotatable.iter().map(|e| e.path.clone()).collect();
            sections.row(
                Row::RotateRight,
                when(!rotatable.is_empty(), || {
                    entry_node(Entry::ask(
                        t!("Rotate right"),
                        IconName::RotateCwSquare,
                        MenuEvent::Rotate {
                            paths: rotate_paths.clone(),
                            turn: QuarterTurn::Clockwise,
                        },
                    ))
                }),
            );
            sections.row(
                Row::RotateLeft,
                when(!rotatable.is_empty(), || {
                    entry_node(Entry::ask(
                        t!("Rotate left"),
                        IconName::RotateCcwSquare,
                        MenuEvent::Rotate {
                            paths: rotate_paths.clone(),
                            turn: QuarterTurn::Counterclockwise,
                        },
                    ))
                }),
            );
            if let Some(e) = one.filter(|e| can_wallpaper(e)) {
                sections.row(
                    Row::Desktop,
                    Entry::ask(
                        t!("Set as desktop background"),
                        IconName::Wallpaper,
                        MenuEvent::SetWallpaper { path: e.path.clone() },
                    )
                    .node(),
                );
            }
            sections.row(
                Row::TextInPicture,
                one.filter(|e| windows_reads(e)).map(|e| {
                    Entry::ask(
                        t!("Copy the text in it"),
                        IconName::ScanText,
                        MenuEvent::CopyTextIn { path: path_text(e) },
                    )
                    .node()
                }),
            );
        }

        self.program_and_cloud_rows(sections);
    }

    /// Programs, disk images and cloud files.
    fn program_and_cloud_rows(&self, sections: &mut Parts) {
        let Facts {
            c,
            one,
            fixed,
            ref blocked,
            cloud,
            ..
        } = *self;
        // Programs, scripts and installers: Windows asks for administrator approval.
        let loose = |e: &&FileEntry| !e.dir && self.in_reach() && !is_recycle_bin(&c.folder);
        let mut program_rows = Parts::default();
        program_rows.row(
            Row::AsAdmin,
            one.filter(|e| loose(e) && is_program(&e.name)).map(|e| {
                Entry::task(
                    t!("Run as administrator"),
                    IconName::ShieldCheck,
                    Task::RunAsAdmin(e.path.clone()),
                )
                .node()
            }),
        );
        // Unblock takes the downloaded-from-the-internet mark off every file listed.
        program_rows.row(
            Row::Unblock,
            when(!blocked.is_empty(), || {
                entry_node(Entry::ask(
                    if blocked.len() > 1 {
                        plural_sentence(blocked.len(), "Unblock {n} file", "Unblock {n} files", &[]).into()
                    } else {
                        t!("Unblock")
                    },
                    IconName::LockOpen,
                    MenuEvent::Unblock {
                        paths: blocked.iter().map(|e| e.path.clone()).collect(),
                    },
                ))
            }),
        );
        if !program_rows.is_empty() {
            sections.heading(MenuHeading::Program, t!("Program"));
            sections.append(program_rows);
        }

        if let Some(e) = one.filter(|e| is_disk_image(e) && !fixed) {
            sections.heading(MenuHeading::DiskImage, t!("Disk image"));
            sections.row(
                Row::Mount,
                Entry::ask(t!("Mount"), IconName::Disc3, MenuEvent::Mount { path: e.path.clone() }).node(),
            );
        }
        if let Some(Cloud { kept, freed }) = cloud {
            sections.heading(MenuHeading::Cloud, t!("Cloud file"));
            sections.row(
                Row::KeepOnDevice,
                Entry::ask(
                    t!("Always keep on this device"),
                    IconName::CloudDownload,
                    MenuEvent::CloudPin {
                        paths: self.target_paths(),
                        state: if kept { CloudPin::Auto } else { CloudPin::Keep },
                    },
                )
                .checked(kept)
                .node(),
            );
            sections.row(
                Row::FreeSpace,
                Entry::ask(
                    t!("Free up space"),
                    IconName::CloudOff,
                    MenuEvent::CloudPin {
                        paths: self.target_paths(),
                        state: CloudPin::Free,
                    },
                )
                .disabled_because(freed, Some(&t!("It is online only already")))
                .node(),
            );
        }
    }

    /// Organize: send to, copy and move to the other pane, into a new folder and out of one, compress, compare and
    /// rename.
    pub(super) fn organize_rows(&self, m: &mut Parts) {
        let Facts {
            c,
            one,
            fixed,
            kept,
            ref why_kept,
            ref why_no_other,
            ..
        } = *self;
        let other = self.other();
        // Not in the Recycle Bin's menu (it has its own), and not for what can't be moved or copied from here.
        if !fixed {
            m.row(Row::SendTo, send_to::menu(&self.target_paths(), why_kept.as_ref()));
        }
        if c.split {
            let name = c.other_folder.as_deref();
            let (copy, in_full) = named(name, |name| match name {
                Some(name) => t!("Copy to “{name}” in the other pane", name = name),
                None => t!("Copy to the other pane"),
            });
            m.row(
                Row::CopyAcross,
                Entry::ask(
                    copy,
                    IconName::CopyPlus,
                    MenuEvent::CopyToOtherPane {
                        paths: self.target_paths(),
                        kind: JobKind::Copy,
                    },
                )
                .in_full(in_full)
                .disabled_because(!other, why_no_other.as_ref())
                .node(),
            );
            let (go, in_full) = named(name, |name| match name {
                Some(name) => t!("Move to “{name}” in the other pane", name = name),
                None => t!("Move to the other pane"),
            });
            m.row(
                Row::MoveAcross,
                Entry::ask(
                    go,
                    IconName::FolderOutput,
                    MenuEvent::CopyToOtherPane {
                        paths: self.target_paths(),
                        kind: JobKind::Move,
                    },
                )
                .in_full(in_full)
                .disabled_because(!other || kept, if other { why_kept } else { why_no_other }.as_ref())
                .node(),
            );
        }
        // A folder is mostly made for several items; for one the row is under More.
        if one.is_none() {
            m.row(Row::GroupMany, self.new_folder_row());
        }
        m.row(Row::TakeOut, self.take_out_row());
    }

    /// Why nothing goes into a new folder here, or out of one: it can't be changed, or a search shows items of many
    /// folders.
    fn why_not_moved(&self) -> Option<SharedString> {
        self.why_kept.clone().or_else(|| self.c.find.then(why_find))
    }

    /// Put in a new folder, for items that are all in the folder it is made in: what Recent and the Gallery list is not.
    pub(super) fn new_folder_row(&self) -> Option<Node> {
        let Facts { c, targets, .. } = *self;
        if self.device.is_some() {
            return None;
        }
        let why = self.why_not_moved();
        let together = self.in_shell_menu() && !is_recent(&c.folder) && !is_gallery(&c.folder);
        when(together || why.is_some(), || {
            Entry::ask(
                // For translators: a command for the selected files and folders: a folder is made, and they go into it.
                t!("Put in a new folder"),
                IconName::FolderPlus,
                MenuEvent::PutInNewFolder { items: targets.into() },
            )
            .key_of(&actions::PutInNewFolder)
            .disabled_because(why.is_some(), why.as_ref())
            .node()
        })
    }

    /// Take everything out of the one folder, unless it was counted and nothing is in it.
    fn take_out_row(&self) -> Option<Node> {
        let folder = self.c.comes_apart.clone()?;
        let probed = self.c.probed.as_ref();
        let counted = probed.and_then(|probed| probed.inside).filter(|inside| inside.done);
        if counted.is_some_and(|inside| (inside.files, inside.folders, inside.bytes) == (0, 0, 0)) {
            return None;
        }
        let why = self.why_not_moved();
        let (label, in_full) = named(Some(&folder.name), |name| {
            // For translators: what is in the folder moves up one level, beside it, and the folder goes to the Recycle Bin.
            t!("Take everything out of “{name}”", name = name.unwrap_or_default())
        });
        Some(
            Entry::ask(label, IconName::FolderUp, MenuEvent::TakeOut { folder })
                .in_full(in_full)
                .disabled_because(why.is_some(), why.as_ref())
                .node(),
        )
    }

    /// Compress, compare and batch rename.
    pub(super) fn compress_and_compare_rows(&self, m: &mut Parts) {
        let Facts {
            c,
            targets,
            one,
            n,
            kept,
            pair,
            other_chosen,
            namesake,
            ..
        } = *self;
        // The archive goes beside what is in it.
        let changes = !kept && self.in_reach();
        if changes {
            m.row(Row::Compress, self.compress_menu());
        }
        if let Some((a, b)) = pair {
            let compare = |a: &str, b: &str| t!("Compare “{a}” and “{b}”", a = a, b = b);
            let (short_a, short_b) = both_short(&a.name, &b.name);
            m.row(
                Row::Compare,
                Entry::ask(
                    compare(&short_a, &short_b),
                    IconName::GitCompareArrows,
                    MenuEvent::Compare {
                        left: path_text(a),
                        right: path_text(b),
                    },
                )
                .in_full(compare(&a.name, &b.name))
                .hint_of(Command::CompareFiles)
                .node(),
            );
        }
        let compare_with = |other: &FileEntry| {
            named(Some(&other.name), |name| {
                t!(
                    "Compare with “{name}” in the other pane",
                    name = name.unwrap_or_default()
                )
            })
        };
        if let (Some(e), Some(chosen)) = (one, other_chosen) {
            let (left, right) = if c.reads_first {
                (path_text(e), path_text(chosen))
            } else {
                (path_text(chosen), path_text(e))
            };
            let (label, in_full) = compare_with(chosen);
            m.row(
                Row::Compare,
                Entry::ask(label, IconName::GitCompareArrows, MenuEvent::Compare { left, right })
                    .in_full(in_full)
                    .hint_of(Command::CompareFiles)
                    .node(),
            );
        }
        if let (Some(e), Some(other)) = (one, namesake) {
            let (left, right) = if c.reads_first {
                (path_text(e), path_text(other))
            } else {
                (path_text(other), path_text(e))
            };
            let (label, in_full) = compare_with(e);
            let entry =
                Entry::ask(label, IconName::GitCompareArrows, MenuEvent::Compare { left, right }).in_full(in_full);
            // Ctrl+M compares the pair it can tell; with two ways to compare it is the other one's.
            m.row(
                Row::Compare,
                if other_chosen.is_some() {
                    entry
                } else {
                    entry.hint_of(Command::CompareFiles)
                }
                .node(),
            );
        }
        if one.is_none() && changes {
            m.row(Row::RenameMany, rename_many(n).node());
            // Beside it, as renaming many is what the menu is for; one item's is under More.
            m.row(Row::RenameManyAs, quick::rename_as_menu(targets, &c.data));
        }
    }

    /// The Compress to submenu: a format each, then with a password, then what becomes of the originals and where the archive
    /// is made.
    fn compress_menu(&self) -> Node {
        let paths = &self.paths;
        let ArchiveSettings {
            deletes_originals,
            in_other_pane,
            ..
        } = self.c.archives;
        let toggle = |label: SharedString, switch: Switch, on: bool| {
            let mut entry = Entry::new(label, IconName::Check, Run::Toggle(switch)).checked(on);
            entry.icon = None;
            entry
        };
        let compress = |label: SharedString, format| {
            Some(
                Entry::ask(
                    label,
                    IconName::FileArchive,
                    MenuEvent::Compress {
                        paths: paths.clone(),
                        format,
                    },
                )
                .node(),
            )
        };
        Node::menu(
            t!("Compress to"),
            IconName::FileArchive,
            vec![
                compress(t!("Zip file"), CompressFormat::Zip),
                compress(t!("7z file"), CompressFormat::SevenZ),
                compress(t!("tar.zst file"), CompressFormat::TarZst),
                Some(separator()),
                Some(
                    Entry::ask(
                        t!("With a password…"),
                        IconName::KeyRound,
                        MenuEvent::CompressWithPassword { paths: paths.clone() },
                    )
                    .node(),
                ),
                Some(separator()),
                // For translators: turned on and off in the menu "Compress to". The originals are the files that are
                // compressed. They go to the Recycle Bin once the archive is made.
                Some(
                    toggle(
                        t!("Delete the originals afterwards"),
                        Switch::DeletesOriginals,
                        deletes_originals,
                    )
                    .node(),
                ),
                when(self.c.split, || {
                    // For translators: turned on and off in the menu "Compress to". "It" is the new archive.
                    let label = t!("Save it in the other pane");
                    // Beside the items, while there is no folder for it there.
                    toggle(label, Switch::InOtherPane, in_other_pane)
                        .disabled_because(
                            !self.c.other_holds_archive,
                            Some(&t!("Open a folder in the other pane first")),
                        )
                        .node()
                }),
            ],
        )
    }
}

/// How many characters of a file's or a folder's name stand in a row's words, and of two names there together.
const ONE_NAME: usize = 20;
const TWO_NAMES: usize = 28;

/// The words that a row has with `name` in them, if there is one: with the name shortened, so that a long one doesn't make
/// the menu wide, and in full.
fn named(name: Option<&str>, words: impl Fn(Option<&str>) -> SharedString) -> (SharedString, SharedString) {
    let short = name.map(|name| shortened(name, ONE_NAME));
    (words(short.as_deref()), words(name))
}

/// Two names as they stand together in a row's words. One that is short leaves its room to the other.
fn both_short<'a>(a: &'a str, b: &'a str) -> (Cow<'a, str>, Cow<'a, str>) {
    let beside = |other: &str| TWO_NAMES.saturating_sub(other.chars().count()).max(TWO_NAMES / 2);
    (shortened(a, beside(b)), shortened(b, beside(a)))
}

/// The row that renames `n` items in one go, in the quick strip and in the menu.
fn rename_many(n: usize) -> Entry {
    Entry::command(
        plural_sentence(n, "Rename {n} item…", "Rename {n} items…", &[]).into(),
        IconName::PenLine,
        Command::BatchRename,
    )
    .hint_of(Command::Rename)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_long_names_share_the_room_and_a_short_one_leaves_it_to_the_other() {
        let long = "Northern Lights (theme) final mix 3.mp3";
        assert_eq!(both_short("a.txt", "b.txt"), ("a.txt".into(), "b.txt".into()));
        let (first, second) = both_short(long, long);
        assert_eq!((first.chars().count(), &first), (TWO_NAMES / 2, &second));
        let (first, second) = both_short(long, "b.txt");
        assert_eq!((first.chars().count(), second.as_ref()), (TWO_NAMES - 5, "b.txt"));
    }
}
