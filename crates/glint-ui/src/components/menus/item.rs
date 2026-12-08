//! The menu of one or more items: a right-click on a file or folder, or the menu key.
//!
//! [`item_menu`] only reads: it is given the items and the facts about the pane they are in ([`ItemCtx`]) and returns
//! the menu as data. Choosing an item is [`Run`](super::spec::Run)'s business.
//!
//! "fixed" below means inside an archive or listed from the index in a folder Windows keeps closed: nothing changes
//! there, so what would is greyed out or left off, and the menu ends with a note saying why.

use super::data::MenuData;
use super::event::{CloudPin, CompressFormat, MenuEvent};
use super::kinds::{can_rotate, can_wallpaper, is_picture_file, on_a_drive, on_disk};
use super::quick;
use super::send_to;
use super::spec::{Command, Entry, Node, Task, separator, visible_items, when};
use crate::explorer::is_disk_image;
use crate::explorer::same_item;
use crate::kit::prelude::*;
use crate::t;
use glint_model::entries::{
    CloudState, FileEntry, InArchive, attr, cloud_state, is_archive_file, is_archived, is_browsable, is_closed,
    is_cloud_file, is_online_only, is_recycled,
};
use glint_model::marks::shown;
use glint_model::paths::{into_text, is_gallery, is_recent, is_recycle_bin, same_path};
use std::path::{Path, PathBuf};

/// The pictures Windows' text recognition reads.
const TEXT_PICTURES: &[&str] = &["png", "jpg", "jpeg", "jpe", "bmp", "gif", "tif", "tiff", "webp"];

/// The facts about the pane the items are in. Built by the host from the explorer, the saved state and
/// [`MenuData`]; tests build it by hand.
#[derive(Clone, Debug, Default)]
pub struct ItemCtx {
    /// The pane, for "Open in the other pane" and for which side Compare puts a file.
    pub pane: usize,
    /// The folder shown (`path`).
    pub folder: String,
    /// A search's results are shown (`find`).
    pub find: bool,
    /// The archive the folder is in.
    pub archive: Option<InArchive>,
    /// Two panes are shown.
    pub dual: bool,
    /// The other pane's folder, when there is one to copy or move into: its display name.
    pub other_folder: Option<String>,
    /// The files chosen in the other pane, on disk.
    pub other_selected: Vec<FileEntry>,
    /// The other pane's folder and the files in it, when it has no search or archive shown.
    pub other_listing: Option<(String, std::sync::Arc<[FileEntry]>)>,
    /// The pinned folders (`pinned`).
    pub pinned: Vec<String>,
    /// The editor Settings names (`editorPath`), and its name for the menu.
    pub editor_path: String,
    /// What the editor is called ("Code" for `...\Code.exe`).
    pub editor_name: String,
    /// The lists from [`MenuData`].
    pub data: MenuData,
    /// What was found out about the one target: decides the rows that depend on it.
    pub probed: Option<glint_model::aware::Probed>,
    /// The targets Windows is known to have marked as downloaded from the internet. A file whose mark isn't known
    /// yet isn't in it.
    pub blocked: Vec<PathBuf>,
}

/// What the menu's parts share: the items and what was worked out about them.
struct Facts<'a> {
    targets: &'a [FileEntry],
    c: &'a ItemCtx,
    one: Option<&'a FileEntry>,
    paths: Vec<String>,
    folders: Vec<&'a FileEntry>,
    archived: Option<InArchive>,
    closed: bool,
    fixed: bool,
    why_fixed: Option<SharedString>,
    why_no_other: Option<SharedString>,
    rotatable: Vec<&'a FileEntry>,
    /// The files whose "downloaded from the internet" mark can be taken off.
    blocked: Vec<&'a FileEntry>,
    /// Set when every item is a cloud-synced file on this device.
    cloud: Option<Cloud>,
    pair: Option<(&'a FileEntry, &'a FileEntry)>,
    other_chosen: Option<&'a FileEntry>,
    namesake: Option<&'a FileEntry>,
    n: usize,
    archive_file: Option<&'a FileEntry>,
    folder_one: Option<&'a FileEntry>,
}

/// What a cloud-synced selection is, as far as its menu goes.
#[derive(Clone, Copy)]
struct Cloud {
    /// Always kept on this device.
    kept: bool,
    /// Online only already.
    freed: bool,
}

impl<'a> Facts<'a> {
    /// Works out what the menu's parts share from the items and the pane they are in.
    fn new(targets: &'a [FileEntry], c: &'a ItemCtx) -> Self {
        let one: Option<&FileEntry> = match targets {
            [only] => Some(only),
            _ => None,
        };
        let paths: Vec<String> = targets.iter().map(path_text).collect();
        // Archives open like folders: in a new tab too.
        let folders: Vec<&FileEntry> = targets.iter().filter(|e| e.dir || is_archive_file(e)).collect();
        // Inside an archive nothing changes: what would is greyed out, and opening a file extracts it.
        let archived = targets.iter().any(is_archived).then(|| c.archive.clone()).flatten();
        // Listed from the index (Windows keeps their folder closed): nothing changes, and only folders open.
        let closed = targets.iter().any(is_closed);
        let fixed = archived.is_some() || closed;
        // Why what changes things is greyed out: the first cause that holds.
        let why_fixed: Option<SharedString> = if archived.is_some() {
            Some(t!("Nothing changes inside an archive"))
        } else if closed {
            Some(t!("Windows keeps this folder closed"))
        } else {
            None
        };
        let why_no_other = Some(t!("The other pane shows nothing that can take items"));
        let rotatable: Vec<&FileEntry> = if fixed {
            Vec::new()
        } else {
            targets.iter().filter(|e| can_rotate(e)).collect()
        };
        // Windows marks downloaded files, not folders, and inside an archive or a closed folder the mark stays.
        let blocked: Vec<&FileEntry> = if fixed {
            Vec::new()
        } else {
            targets
                .iter()
                .filter(|e| !e.dir && c.blocked.contains(&e.path))
                .collect()
        };
        // OneDrive and other cloud-synced items: always kept on this device (or not), or freed up.
        let cloud = (!fixed && targets.iter().all(|e| on_disk(e) && is_cloud_file(e))).then(|| Cloud {
            kept: targets.iter().all(|e| e.attrs & attr::PINNED != 0),
            freed: targets
                .iter()
                .all(|e| !e.dir && cloud_state(e) == Some(CloudState::Online)),
        });
        // Two files side by side: the two chosen in this pane, the one chosen here against the one chosen in the
        // other pane, or its namesake in the other pane.
        let pair = match targets {
            [a, b] if !fixed && !a.dir && !b.dir => Some((a, b)),
            _ => None,
        };
        let other_chosen = match (one, c.other_selected.as_slice()) {
            (Some(e), [chosen]) if c.dual && !e.dir && !fixed && !same_item(&e.path, &chosen.path) => Some(chosen),
            _ => None,
        };
        let namesake_entry = one.filter(|e| !e.dir && !fixed && c.dual).and_then(|e| {
            let (other_path, entries) = c.other_listing.as_ref()?;
            if same_path(&c.folder, other_path) {
                return None;
            }
            entries.iter().find(|o| !o.dir && o.lower == e.lower && on_disk(o))
        });
        let namesake = namesake_entry.filter(|n| !other_chosen.is_some_and(|chosen| same_item(&chosen.path, &n.path)));

        let n = targets.len();
        let archive_file = one.filter(|e| is_archive_file(e));
        let folder_one = one.filter(|e| e.dir);
        Facts {
            targets,
            c,
            one,
            paths,
            folders,
            archived,
            closed,
            fixed,
            why_fixed,
            why_no_other,
            rotatable,
            blocked,
            cloud,
            pair,
            other_chosen,
            namesake,
            n,
            archive_file,
            folder_one,
        }
    }

    /// The other pane shows a folder that can take items.
    fn other(&self) -> bool {
        self.c.other_folder.is_some()
    }

    /// The items' paths, for the events that act on the items themselves.
    fn target_paths(&self) -> Vec<PathBuf> {
        self.targets.iter().map(|e| e.path.clone()).collect()
    }

    /// The one item is a folder or an archive, which open in place.
    fn browses(&self) -> bool {
        self.one.is_some_and(|e| e.dir || is_archive_file(e))
    }

    /// The app Windows opens the one item in, when Open hands it to an app and the probe has returned the app's
    /// name. Glint opens folders and archives itself and mounts disk images, a program runs, a shortcut opens its
    /// target (whose app isn't known), and a file in an archive or a closed folder isn't opened where it is.
    fn opens_in(&self) -> Option<&str> {
        self.one
            .filter(|e| {
                !e.dir
                    && on_disk(e)
                    && !is_archive_file(e)
                    && !is_disk_image(e)
                    && !is_program(&e.name)
                    && !matches!(e.ext(), "lnk" | "url")
            })
            .and(self.c.probed.as_ref())
            .and_then(|probed| probed.opens_with.as_deref())
    }

    /// The one item is pinned to the sidebar.
    fn pinned(&self) -> bool {
        self.one.is_some_and(|e| self.c.pinned.iter().any(|p| p == &e.path))
    }
}

/// The menu for `targets` (never empty).
pub fn item_menu(targets: &[FileEntry], c: &ItemCtx) -> Vec<Node> {
    if targets.is_empty() {
        return Vec::new();
    }
    if targets.iter().any(is_recycled) {
        return visible_items(recycled_menu(targets).into_iter().flatten().collect());
    }
    let f = Facts::new(targets, c);

    // Quick-action icon bar at the top, in Windows 11's order.
    let strip = f.quick_strip();
    let mut m: Vec<Option<Node>> = Vec::new();
    m.push(Some(Node::Strip(strip)));
    // The labels' dots, right under the strip; an item that can't be marked has none, nor has a PC with no labels.
    if !f.fixed && !c.data.labels.is_empty() {
        m.push(Some(swatches(&f.paths, &c.data)));
    }

    f.lead_open_rows(&mut m);
    f.lead_app_rows(&mut m);

    // A section is a heading, the kind's most used rows, and "More … tools" with the rest. A mixed selection
    // gets each kind's section; what can't apply to anything chosen isn't there.
    m.extend(f.kind_sections());
    m.push(Some(separator()));

    f.organize_rows(&mut m);
    f.compress_and_compare_rows(&mut m);

    let mut more: Vec<Option<Node>> = Vec::new();
    f.more_file_rows(&mut more);
    f.more_tool_rows(&mut more);
    m.push(Some(Node::menu(t!("More"), IconName::Ellipsis, more)));
    m.push(Some(separator()));

    f.end_rows(&mut m);
    visible_items(m.into_iter().flatten().collect())
}

impl Facts<'_> {
    /// The quick-action strip: Cut, Copy, Rename, Copy path, Share, Pin and Delete.
    fn quick_strip(&self) -> Vec<Entry> {
        let Facts {
            targets,
            one,
            ref paths,
            n,
            fixed,
            ref why_fixed,
            ..
        } = *self;
        let pinned = self.pinned();
        let mut strip: Vec<Entry> = vec![
            Entry::command(t!("Cut"), IconName::Scissors, Command::Cut).disabled_because(fixed, why_fixed.as_ref()),
            Entry::command(t!("Copy"), IconName::Copy, Command::Copy),
        ];
        if let Some(e) = one.filter(|e| e.dir) {
            strip.push(
                Entry::ask(
                    t!("Paste into folder"),
                    IconName::ClipboardPaste,
                    MenuEvent::PasteInto { folder: e.path.clone() },
                )
                .disabled_because(fixed, why_fixed.as_ref()),
            );
        }
        strip.push(
            if one.is_some() {
                Entry::command(t!("Rename"), IconName::PenLine, Command::Rename)
            } else {
                Entry::command(t!("Rename {n} items…", n = n), IconName::PenLine, Command::BatchRename).hinted("F2")
            }
            .disabled_because(fixed, why_fixed.as_ref()),
        );
        strip.push(Entry::command(
            if n == 1 { t!("Copy path") } else { t!("Copy paths") },
            IconName::ClipboardCopy,
            Command::CopyPath,
        ));
        // Windows' Share takes files, not folders.
        if !fixed && targets.iter().all(|e| !e.dir) {
            strip.push(Entry::ask(
                t!("Share…"),
                IconName::Share2,
                MenuEvent::Share { paths: paths.clone() },
            ));
        }
        if let Some(e) = one.filter(|e| e.dir) {
            strip.push(
                Entry::task(
                    if pinned {
                        t!("Unpin from sidebar")
                    } else {
                        t!("Pin to sidebar")
                    },
                    if pinned { IconName::PinOff } else { IconName::Pin },
                    Task::TogglePin(path_text(e)),
                )
                .active(pinned),
            );
        }
        strip.push(
            Entry::command(t!("Delete"), IconName::Trash, Command::Delete)
                .danger(!fixed)
                .disabled_because(fixed, why_fixed.as_ref()),
        );
        strip
    }

    /// The rows the menu leads with: Open, where the item is, archives and folders in tabs.
    fn lead_open_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            c,
            one,
            ref paths,
            n,
            ref folders,
            ..
        } = *self;
        let browses = self.browses();
        m.push(Some(
            Entry::command(
                if let Some(app) = self.opens_in() {
                    t!("Open in {app}", app = isolate(app.to_string()))
                } else if browses || n == 1 {
                    t!("Open")
                } else {
                    t!("Open {n} items", n = n)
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
        ));
        // Search results, Recent and the Gallery show files from everywhere: the way to the folder is next to Open.
        if let Some(e) = one.filter(|_| c.find || is_recent(&c.folder) || is_gallery(&c.folder)) {
            m.push(Some(
                Entry::ask(
                    t!("Open file location"),
                    IconName::FolderInput,
                    MenuEvent::OpenFileLocation { path: e.path.clone() },
                )
                .node(),
            ));
        }
        if is_recent(&c.folder) && !c.find {
            m.push(Some(
                Entry::ask(
                    t!("Remove from Recent"),
                    IconName::ClockArrowLeft,
                    MenuEvent::ForgetRecent { paths: paths.clone() },
                )
                .node(),
            ));
        }
        self.archive_rows(m);
        // Several folders open in tabs; one folder in a tab, beside this pane, or in a terminal.
        if one.is_none() && !folders.is_empty() {
            m.push(Some(
                Entry::task(
                    if folders.len() > 1 {
                        t!("Open {n} folders in new tabs", n = folders.len())
                    } else {
                        t!("Open in new tab")
                    },
                    IconName::SquarePlus,
                    Task::OpenInNewTabs(folders.iter().map(|f| path_text(f)).collect()),
                )
                .hint_of(Command::OpenInNewTab)
                .node(),
            ));
        }
    }

    /// What an archive file offers: its extracted folder, extracting it here, and opening it with its app.
    fn archive_rows(&self, m: &mut Vec<Option<Node>>) {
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
            m.push(Some(
                Entry::task(
                    t!("Open extracted folder"),
                    IconName::FolderOpen,
                    Task::OpenExtracted(folder),
                )
                .node(),
            ));
        }
        if let Some(e) = archive_file.filter(|_| !fixed) {
            m.push(Some(
                Entry::ask(
                    t!("Extract here"),
                    IconName::ArchiveRestore,
                    MenuEvent::ExtractHere { path: e.path.clone() },
                )
                .node(),
            ));
        }
        if let Some(e) = archive_file.filter(|_| !closed) {
            m.push(Some(
                Entry::ask(
                    t!("Open with its app"),
                    IconName::AppWindow,
                    MenuEvent::OpenWithItsApp {
                        path: e.path.clone(),
                        extract_first: archived.is_some(),
                    },
                )
                .node(),
            ));
        }
    }

    /// The rows that follow: a folder in a pane or a terminal, a file in an app or the editor, Quick Look.
    fn lead_app_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            c,
            one,
            closed,
            fixed,
            ref archived,
            folder_one,
            ..
        } = *self;
        if let Some(e) = folder_one {
            m.push(Some(
                Entry::task(
                    t!("Open in new tab"),
                    IconName::SquarePlus,
                    Task::OpenInNewTabs(vec![path_text(e)]),
                )
                .hint_of(Command::OpenInNewTab)
                .node(),
            ));
        }
        if let Some(e) = folder_one.filter(|e| !closed && !is_recycled(e)) {
            m.push(Some(
                Entry::task(
                    if c.dual {
                        t!("Open in the other pane")
                    } else {
                        t!("Open side by side")
                    },
                    IconName::Columns2,
                    Task::OpenInOtherPane {
                        path: path_text(e),
                        from: c.pane,
                    },
                )
                .node(),
            ));
        }
        if let Some(e) = folder_one.filter(|_| !fixed) {
            m.push(Some(
                Entry::task(
                    t!("Open in Terminal"),
                    IconName::SquareTerminal,
                    Task::OpenTerminal(path_text(e)),
                )
                .node(),
            ));
        }
        // A file: choose the app, or the editor Settings names, then a look at it.
        if let Some(e) = one.filter(|e| !e.dir && !closed && !is_archive_file(e)) {
            let run = if archived.is_some() {
                Entry::ask(
                    t!("Open with…"),
                    IconName::AppWindow,
                    MenuEvent::OpenWithPicker { path: e.path.clone() },
                )
            } else {
                Entry::task(t!("Open with…"), IconName::AppWindow, Task::OpenWith(e.path.clone()))
            };
            m.push(Some(run.node()));
        }
        if let Some(e) = one.filter(|e| !e.dir && !closed && !c.editor_name.is_empty()) {
            m.push(Some(
                Entry::ask(
                    t!("Open with {editor}", editor = c.editor_name),
                    IconName::Code,
                    MenuEvent::OpenWithEditor {
                        path: e.path.clone(),
                        editor: c.editor_path.trim().to_string(),
                        extract_first: archived.is_some(),
                    },
                )
                .node(),
            ));
        }
        if one.is_some_and(|e| !e.dir) {
            m.push(Some(
                Entry::command(t!("Quick Look"), IconName::Eye, Command::QuickLook).node(),
            ));
        }
    }

    /// What kind of thing it is: a heading and the rows of each kind that applies to the items.
    fn kind_sections(&self) -> Vec<Option<Node>> {
        let Facts {
            targets,
            one,
            ref rotatable,
            ..
        } = *self;
        let readable_picture =
            |e: &&FileEntry| !e.dir && on_disk(e) && !is_online_only(e) && TEXT_PICTURES.contains(&e.ext());
        let pic_count = targets
            .iter()
            .filter(|e| is_picture_file(e) || can_rotate(e) || can_wallpaper(e) || readable_picture(e))
            .count();
        let any_picture = pic_count > 0;
        let mut sections: Vec<Option<Node>> = Vec::new();

        if any_picture {
            sections.push(Some(Node::Heading(if pic_count > 1 {
                t!("Pictures")
            } else {
                t!("Picture")
            })));
            let rotate_paths: Vec<String> = rotatable.iter().map(|e| path_text(e)).collect();
            sections.push(when(!rotatable.is_empty(), || {
                entry_node(Entry::ask(
                    t!("Rotate right"),
                    IconName::RotateCwSquare,
                    MenuEvent::Rotate {
                        paths: rotate_paths.clone(),
                        clockwise: true,
                    },
                ))
            }));
            sections.push(when(!rotatable.is_empty(), || {
                entry_node(Entry::ask(
                    t!("Rotate left"),
                    IconName::RotateCcwSquare,
                    MenuEvent::Rotate {
                        paths: rotate_paths.clone(),
                        clockwise: false,
                    },
                ))
            }));
            if let Some(e) = one.filter(|e| can_wallpaper(e)) {
                sections.push(Some(
                    Entry::ask(
                        t!("Set as desktop background"),
                        IconName::Wallpaper,
                        MenuEvent::SetWallpaper { path: path_text(e) },
                    )
                    .node(),
                ));
            }
            sections.push(one.filter(readable_picture).map(|e| {
                Entry::ask(
                    t!("Copy the text in it"),
                    IconName::ScanText,
                    MenuEvent::CopyTextIn { path: path_text(e) },
                )
                .node()
            }));
        }

        self.program_and_cloud_rows(&mut sections);
        sections
    }

    /// Programs, disk images and cloud files.
    fn program_and_cloud_rows(&self, sections: &mut Vec<Option<Node>>) {
        let Facts {
            c,
            one,
            ref paths,
            fixed,
            closed,
            ref archived,
            ref blocked,
            cloud,
            ..
        } = *self;
        // Programs, scripts and installers: Windows asks for administrator approval.
        let loose = |e: &&FileEntry| !e.dir && !closed && archived.is_none() && !is_recycle_bin(&c.folder);
        let program_rows: Vec<Option<Node>> = vec![
            one.filter(|e| loose(e) && is_program(&e.name)).map(|e| {
                Entry::task(
                    t!("Run as administrator"),
                    IconName::ShieldCheck,
                    Task::RunAsAdmin(path_text(e)),
                )
                .node()
            }),
            // Unblock takes the downloaded-from-the-internet mark off every file listed.
            when(!blocked.is_empty(), || {
                entry_node(Entry::ask(
                    if blocked.len() > 1 {
                        t!("Unblock {n} files", n = blocked.len())
                    } else {
                        t!("Unblock")
                    },
                    IconName::LockOpen,
                    MenuEvent::Unblock {
                        paths: blocked.iter().map(|e| path_text(e)).collect(),
                    },
                ))
            }),
        ];
        if program_rows.iter().any(Option::is_some) {
            sections.push(Some(Node::Heading(t!("Program"))));
            sections.extend(program_rows);
        }

        if let Some(e) = one.filter(|e| is_disk_image(e) && !fixed) {
            sections.push(Some(Node::Heading(t!("Disk image"))));
            sections.push(Some(
                Entry::ask(t!("Mount"), IconName::Disc3, MenuEvent::Mount { path: e.path.clone() }).node(),
            ));
        }
        if let Some(Cloud { kept, freed }) = cloud {
            sections.push(Some(Node::Heading(t!("Cloud file"))));
            sections.push(Some(
                Entry::ask(
                    t!("Always keep on this device"),
                    IconName::CloudDownload,
                    MenuEvent::CloudPin {
                        paths: paths.clone(),
                        state: if kept { CloudPin::Auto } else { CloudPin::Keep },
                    },
                )
                .checked(kept)
                .node(),
            ));
            sections.push(Some(
                Entry::ask(
                    t!("Free up space"),
                    IconName::CloudOff,
                    MenuEvent::CloudPin {
                        paths: paths.clone(),
                        state: CloudPin::Free,
                    },
                )
                .disabled_because(freed, Some(&t!("It is online only already")))
                .node(),
            ));
        }
    }

    /// Organize: send to, copy and move to the other pane, compress, compare and rename.
    fn organize_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            c,
            fixed,
            ref why_fixed,
            ref why_no_other,
            ..
        } = *self;
        let other = self.other();
        // Not in the Recycle Bin's menu (it has its own), and not for what can't be moved or copied from here.
        if !fixed {
            m.push(Some(send_to::menu(&self.target_paths())));
        }
        if c.dual {
            let name = c.other_folder.clone();
            m.push(Some(
                Entry::ask(
                    match &name {
                        Some(name) => t!("Copy to “{name}” in the other pane", name = name),
                        None => t!("Copy to the other pane"),
                    },
                    IconName::CopyPlus,
                    MenuEvent::CopyToOtherPane {
                        paths: self.target_paths(),
                        moving: false,
                    },
                )
                .disabled_because(!other, why_no_other.as_ref())
                .node(),
            ));
            m.push(Some(
                Entry::ask(
                    match &name {
                        Some(name) => t!("Move to “{name}” in the other pane", name = name),
                        None => t!("Move to the other pane"),
                    },
                    IconName::FolderOutput,
                    MenuEvent::CopyToOtherPane {
                        paths: self.target_paths(),
                        moving: true,
                    },
                )
                .disabled_because(!other || fixed, if other { why_fixed } else { why_no_other }.as_ref())
                .node(),
            ));
        }
    }

    /// Compress, compare and batch rename.
    fn compress_and_compare_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            c,
            targets,
            one,
            n,
            fixed,
            pair,
            other_chosen,
            namesake,
            ..
        } = *self;
        if !fixed {
            m.push(Some(self.compress_menu()));
        }
        if let Some((a, b)) = pair {
            m.push(Some(
                Entry::ask(
                    t!("Compare “{a}” and “{b}”", a = a.name, b = b.name),
                    IconName::GitCompareArrows,
                    MenuEvent::Compare {
                        left: path_text(a),
                        right: path_text(b),
                    },
                )
                .hint_of(Command::CompareFiles)
                .node(),
            ));
        }
        if let (Some(e), Some(chosen)) = (one, other_chosen) {
            let (left, right) = if c.pane == 0 {
                (path_text(e), path_text(chosen))
            } else {
                (path_text(chosen), path_text(e))
            };
            m.push(Some(
                Entry::ask(
                    t!("Compare with “{name}” in the other pane", name = chosen.name),
                    IconName::GitCompareArrows,
                    MenuEvent::Compare { left, right },
                )
                .hint_of(Command::CompareFiles)
                .node(),
            ));
        }
        if let (Some(e), Some(other)) = (one, namesake) {
            let (left, right) = if c.pane == 0 {
                (path_text(e), path_text(other))
            } else {
                (path_text(other), path_text(e))
            };
            let entry = Entry::ask(
                t!("Compare with “{name}” in the other pane", name = e.name),
                IconName::GitCompareArrows,
                MenuEvent::Compare { left, right },
            );
            // Ctrl+M compares the pair it can tell; with two ways to compare it is the other one's.
            m.push(Some(
                if other_chosen.is_some() {
                    entry
                } else {
                    entry.hint_of(Command::CompareFiles)
                }
                .node(),
            ));
        }
        if one.is_none() && !fixed {
            m.push(Some(
                Entry::command(t!("Rename {n} items…", n = n), IconName::PenLine, Command::BatchRename)
                    .hinted("F2")
                    .node(),
            ));
            // Beside it, as renaming many is what the menu is for; one item's is under More.
            m.push(quick::rename_as_menu(targets, &c.data));
        }
    }

    /// The Compress to submenu: a format each, then with a password.
    fn compress_menu(&self) -> Node {
        let paths = &self.paths;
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
            ],
        )
    }

    /// The first rows of More: what belongs to this kind of item, and where to see it.
    fn more_file_rows(&self, more: &mut Vec<Option<Node>>) {
        let Facts {
            one,
            closed,
            fixed,
            ref archived,
            archive_file,
            folder_one,
            ..
        } = *self;
        // What isn't one of the first rows for this kind of item, but is still its own.
        if let Some(e) = archive_file.filter(|_| !closed) {
            more.push(Some(
                Entry::task(
                    t!("Open in new tab"),
                    IconName::SquarePlus,
                    Task::OpenInNewTabs(vec![path_text(e)]),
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
                    Task::Navigate(path_text(e)),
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
                    MenuEvent::OpenInNewWindow { path: path_text(e) },
                )
                .hinted("Ctrl+N")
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
        more.push(Some(separator()));
    }

    /// The rest of More: open in, marks, rename, search and the inspect tools.
    fn more_tool_rows(&self, more: &mut Vec<Option<Node>>) {
        let Facts {
            c,
            targets,
            one,
            ref paths,
            fixed,
            folder_one,
            ..
        } = *self;
        if let Some(e) = one.filter(|_| !fixed && !c.data.openers.is_empty()) {
            more.push(Some(open_in_menu(&path_text(e), &c.data)));
        }
        if !fixed {
            more.push(Some(marks_menu(paths, &c.data)));
        }
        if one.is_some() && !c.find && !fixed {
            more.push(Some(
                Entry::ask(
                    t!("Rename items in this folder…"),
                    IconName::PenLine,
                    MenuEvent::BatchRenameFolder,
                )
                .hinted("Ctrl+Shift+R")
                .node(),
            ));
        }
        if one.is_some() && !fixed {
            more.push(quick::rename_as_menu(targets, &c.data));
        }
        if let Some(e) = folder_one.filter(|_| !fixed) {
            more.push(Some(
                Entry::ask(
                    t!("Search here"),
                    IconName::Search,
                    MenuEvent::SearchText { folder: path_text(e) },
                )
                .node(),
            ));
        }
        more.push(Some(separator()));
        more.push(Some(Node::menu(
            t!("Inspect & check"),
            IconName::ScanSearch,
            vec![
                one.filter(|e| !e.dir && !fixed).map(|e| {
                    Entry::ask(
                        t!("File X-Ray"),
                        IconName::FingerprintPattern,
                        MenuEvent::XRay { path: path_text(e) },
                    )
                    .node()
                }),
                // A checksum file (`.sha256`, `.sha512`, `.b3sum`): the files it lists are checked against it.
                one.filter(|e| !e.dir && !fixed && glint_core::checksums::is_sums_file(&e.name))
                    .map(|e| {
                        Entry::ask(
                            t!("Check files in this folder"),
                            IconName::FileCheck,
                            MenuEvent::CheckSums { path: path_text(e) },
                        )
                        .node()
                    }),
                folder_one.filter(|_| !fixed).map(|e| {
                    Entry::ask(
                        t!("Recent changes"),
                        IconName::FileClock,
                        MenuEvent::Timeline { folder: path_text(e) },
                    )
                    .node()
                }),
            ],
        )));
        more.push(folder_one.filter(|_| !fixed).map(|e| {
            Entry::ask(
                t!("Clean up…"),
                IconName::BrushCleaning,
                MenuEvent::Cleanup { folder: path_text(e) },
            )
            .node()
        }));
    }

    /// The end of the menu: Properties, Windows' own menu and the note on why things are greyed out.
    fn end_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            targets,
            one,
            ref paths,
            ref archived,
            closed,
            ..
        } = *self;
        if one.is_some() && archived.is_none() {
            m.push(Some(
                Entry::command(t!("Properties"), IconName::Info, Command::Properties).node(),
            ));
        }
        if shell_menu_fits(targets) {
            m.push(Some(
                Entry::task(
                    t!("Show more options"),
                    IconName::Ellipsis,
                    Task::WindowsMenu { paths: paths.clone() },
                )
                .hinted("Shift+right-click")
                .node(),
            ));
        }
        if archived.is_some() {
            m.push(Some(read_only_note()));
        }
        if closed {
            m.push(Some(closed_note()));
        }
    }
}

/// The row a marks file's menu is given after the rows it leads with: Import marks… from that file.
pub fn import_marks_row(path: &str, name: &str) -> Option<Node> {
    if !super::kinds::is_marks_file(name) {
        return None;
    }
    let entry = Entry::ask(
        t!("Import marks…"),
        IconName::FileUp,
        MenuEvent::ImportMarks {
            source: Some(path.to_string()),
        },
    );
    Some(Node::Item(entry))
}

/// The note that ends a menu in an archive: why what changes things is greyed out.
pub fn read_only_note() -> Node {
    Entry::note(t!("Read-only: inside an archive"), IconName::PencilOff).node()
}

/// In a folder listed from the index: why nothing opens or changes.
pub fn closed_note() -> Node {
    Entry::note(t!("Read-only: Windows keeps this folder closed"), IconName::FolderLock).node()
}

/// Whether Windows' own menu has these: on disk (not in an archive or the Recycle Bin), and all
/// in one folder.
pub fn shell_menu_fits(targets: &[FileEntry]) -> bool {
    let Some(first) = targets.first() else { return false };
    let folder = first.path.parent();
    targets.iter().all(on_disk)
        && targets.iter().all(|t| match (t.path.parent(), folder) {
            (Some(a), Some(b)) => same_item(a, b),
            (a, b) => a == b,
        })
}

/// A program or script Windows can run as administrator: `/\.(exe|bat|cmd|com|msc)$/i`.
fn is_program(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".exe", ".bat", ".cmd", ".com", ".msc"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn entry_node(entry: Entry) -> Node {
    Node::Item(entry)
}

/// The path of `entry` for the events and tasks, which carry paths as text.
fn path_text(entry: &FileEntry) -> String {
    into_text(entry.path.clone())
}

/// In the Recycle Bin: back where it was deleted from, a look at it, or gone for good.
fn recycled_menu(targets: &[FileEntry]) -> Vec<Option<Node>> {
    let one: Option<&FileEntry> = match targets {
        [only] => Some(only),
        _ => None,
    };
    // The original paths are copied as text.
    let originals: Vec<String> = targets
        .iter()
        .map(|e| into_text(e.origin.as_deref().unwrap_or(Path::new("")).join(&e.name)))
        .collect();
    vec![
        Some(
            Entry::ask(
                if one.is_some() {
                    t!("Restore")
                } else {
                    t!("Restore {n} items", n = targets.len())
                },
                IconName::RotateCcw,
                MenuEvent::Restore {
                    paths: targets.iter().map(|e| e.path.clone()).collect(),
                },
            )
            .node(),
        ),
        one.map(|_| Entry::command(t!("Quick Look"), IconName::Eye, Command::QuickLook))
            .map(Entry::node),
        one.and_then(|e| e.origin.clone()).map(|origin| {
            Entry::task(
                t!("Open the folder it was deleted from"),
                IconName::FolderOpen,
                // A tab's folder is text.
                Task::Navigate(into_text(origin)),
            )
            .node()
        }),
        Some(separator()),
        Some(
            Entry::task(
                if one.is_some() {
                    t!("Copy original path")
                } else {
                    t!("Copy original paths")
                },
                IconName::ClipboardCopy,
                Task::CopyText {
                    text: originals.join("\r\n"),
                    paths: originals.len(),
                },
            )
            .node(),
        ),
        Some(separator()),
        Some(
            Entry::command(t!("Delete for good"), IconName::Trash, Command::Delete)
                .danger(true)
                .node(),
        ),
    ]
}

/// "Open in": each editor, and each terminal (a file's folder in it).
pub fn open_in_menu(path: &str, data: &MenuData) -> Node {
    Node::menu(
        t!("Open in"),
        IconName::AppWindow,
        data.openers
            .iter()
            .map(|o| {
                Some(
                    Entry::task(
                        SharedString::from(o.name),
                        if o.terminal {
                            IconName::SquareTerminal
                        } else {
                            IconName::Code
                        },
                        Task::OpenIn {
                            opener: o.id.to_string(),
                            name: o.name.to_string(),
                            path: path.to_string(),
                        },
                    )
                    .node(),
                )
            })
            .collect(),
    )
}

/// The labels' dots: one entry a label, in the settings' order, checked when every item is
/// shown with it (a 0.16 color tag counts), then "No label". Pressing a dot only says which label: the workspace
/// takes it off when every item has it. An item whose marks aren't read yet counts as having none.
fn swatches(paths: &[String], data: &MenuData) -> Node {
    let has = |path: &String, name: &str| {
        data.marks
            .get(&path.to_lowercase())
            .is_some_and(|marks| shown(&data.labels, marks).label.as_deref() == Some(name))
    };
    let mut dots: Vec<Entry> = data
        .labels
        .iter()
        .map(|label| {
            let all = paths.iter().all(|p| has(p, &label.name));
            Entry::ask(
                label.name.clone().into(),
                IconName::Circle,
                MenuEvent::SetLabel {
                    paths: paths.to_vec(),
                    label: Some(label.name.clone()),
                },
            )
            .toned(label.color)
            .checked(all)
        })
        .collect();
    dots.push(Entry::ask(
        t!("No label"),
        IconName::Circle,
        MenuEvent::SetLabel {
            paths: paths.to_vec(),
            label: None,
        },
    ));
    Node::Swatches(dots)
}

/// The Marks submenu: Tags… and Comment…, then Copy, Paste and Clear marks. The rows are always there; Copy and
/// Clear are greyed out when no item of the menu is known to have a mark. The workspace handles the events.
fn marks_menu(paths: &[String], data: &MenuData) -> Node {
    let marked = paths
        .iter()
        .any(|p| data.marks.get(&p.to_lowercase()).is_some_and(|marks| !marks.is_empty()));
    let why = Some(t!("Nothing here is marked"));
    let items = vec![
        Some(
            Entry::ask(
                t!("Tags…"),
                IconName::Tag,
                MenuEvent::EditTags { paths: paths.to_vec() },
            )
            .node(),
        ),
        Some(
            Entry::ask(
                t!("Comment…"),
                IconName::MessageSquare,
                MenuEvent::EditComment { paths: paths.to_vec() },
            )
            .node(),
        ),
        Some(separator()),
        paths.first().map(|first| {
            Entry::ask(
                t!("Copy marks"),
                IconName::Copy,
                MenuEvent::CopyMarks { path: first.clone() },
            )
            .disabled_because(!marked, why.as_ref())
            .node()
        }),
        Some(
            Entry::ask(
                t!("Paste marks"),
                IconName::ClipboardPaste,
                MenuEvent::PasteMarks { paths: paths.to_vec() },
            )
            .node(),
        ),
        Some(
            Entry::ask(
                t!("Clear marks"),
                IconName::Eraser,
                MenuEvent::ClearMarks { paths: paths.to_vec() },
            )
            .disabled_because(!marked, why.as_ref())
            .node(),
        ),
    ];
    Node::menu(t!("Marks"), IconName::Tag, items)
}
