//! The menu of one or more items: a right-click on a file or folder, or the menu key.
//!
//! [`item_menu`] only reads: it is given the items and the facts about the pane they are in ([`ItemCtx`]) and returns
//! the menu as data. Choosing an item is [`Run`](super::spec::Run)'s business.
//!
//! "fixed" below means inside an archive or listed from the index in a folder Windows keeps closed: nothing changes
//! there, so what would is greyed out or left off, and the menu ends with a note saying why. "kept" adds a server's
//! shares: what is in one changes, but only the server renames, moves and deletes the share itself.

mod more;
mod rows;
mod submenus;

pub(super) use submenus::open_in_menu;
use submenus::{marks_menu, recycled_menu, swatches};

use super::data::MenuData;

use super::event::MenuEvent;
use super::kinds::{can_backdrop, can_rotate, in_shell, kept_by, on_a_drive, on_disk};
use super::parts::{Made, Parts};
use super::quick;
use super::spec::{Command, Entry, Node, Task, visible_items};
use crate::explorer::is_disk_image;
use crate::explorer::same_item;
use crate::kit::prelude::*;
use crate::{notices, t};
use glint_core::shellmenu::Subject;
use glint_model::entries::{
    CloudState, FileEntry, InArchive, attr, cloud_state, is_archive_file, is_archived, is_browsable, is_closed,
    is_cloud_file, is_on_device, is_recycled, older_first,
};
use glint_model::location::Location;
use glint_model::menu_rows::{MenuRow, RowMenu};
use glint_model::paths::{Keeper, device_name, into_text, same_path};
use glint_model::store::ArchiveSettings;
use std::cell::OnceCell;
use std::path::PathBuf;
use std::sync::Arc;

/// The facts about the pane the items are in. Built by the host from the explorer, the saved state and
/// [`MenuData`]; tests build it by hand.
#[derive(Clone, Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "each is one thing about the pane")]
pub struct ItemCtx {
    /// The pane, for "Open in the other pane".
    pub pane: usize,
    /// It comes before the other pane in the order they read in: its file is the left one when two are compared.
    pub reads_first: bool,
    /// The folder shown (`path`).
    pub folder: String,
    /// A search's results are shown (`find`).
    pub find: bool,
    /// The archive the folder is in.
    pub archive: Option<InArchive>,
    /// Files can be added to that archive.
    pub adds_files: bool,
    /// Another pane is shown beside this one.
    pub split: bool,
    /// A folder is opened side by side in this tab. False in dual-pane view, where that is the other pane.
    pub tiles: bool,
    /// The other pane's folder, when there is one to copy or move into: its display name.
    pub other_folder: Option<String>,
    /// The files chosen in the other pane, on disk.
    pub other_selected: Vec<FileEntry>,
    /// The other pane's folder and the files in it, when it has no search or archive shown.
    pub other_listing: Option<(String, Arc<[FileEntry]>)>,
    /// What is pinned to the sidebar, folders and files.
    pub pinned: Vec<Location>,
    /// The editor Settings names (`editorPath`), empty when none is named.
    pub editor_path: PathBuf,
    /// What the editor is called ("Code" for `...\Code.exe`).
    pub editor_name: String,
    /// The lists from [`MenuData`].
    pub data: MenuData,
    /// What was found out about the one target: decides the rows that depend on it.
    pub probed: Option<glint_model::aware::Probed>,
    /// The targets Windows is known to have marked as downloaded from the internet. A file whose mark isn't known
    /// yet isn't in it.
    pub blocked: Vec<PathBuf>,
    /// The one target, when it is a folder that everything can be taken out of
    /// ([`Explorer::can_take_out`](crate::explorer::Explorer::can_take_out)).
    pub comes_apart: Option<FileEntry>,
    /// What Settings say of new archives.
    pub archives: ArchiveSettings,
    /// An archive of the targets can be made in the other pane's folder
    /// ([`Explorer::other_pane_for_archive`](crate::explorer::Explorer::other_pane_for_archive)).
    pub other_holds_archive: bool,
}

/// What the menu's parts share: the items and what was worked out about them.
struct Facts<'a> {
    targets: &'a [FileEntry],
    c: &'a ItemCtx,
    one: Option<&'a FileEntry>,
    /// The items' paths as text: one list, which every row for all of them shares.
    paths: Arc<[String]>,
    /// [`Facts::target_paths`], once a row asked for it.
    target_paths: OnceCell<Arc<[PathBuf]>>,
    folders: Vec<&'a FileEntry>,
    archived: Option<InArchive>,
    closed: bool,
    fixed: bool,
    why_fixed: Option<SharedString>,
    /// The phone, the camera or the player that the items are on: only Windows' shell reaches them there.
    device: Option<&'a str>,
    /// Who alone changes one of the items: the server that shares it, or the phone whose storage it is.
    keeper: Option<Keeper<'a>>,
    kept: bool,
    why_kept: Option<SharedString>,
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
    /// [`Facts::in_shell_menu`], once a row asked for it.
    in_shell_menu: OnceCell<bool>,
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
        let paths: Arc<[String]> = targets.iter().map(path_text).collect();
        // Archives open like folders: in a new tab too.
        let folders: Vec<&FileEntry> = targets.iter().filter(|e| e.dir || is_archive_file(e)).collect();
        // Inside an archive nothing changes: what would is greyed out, and opening a file extracts it.
        let archived = targets.iter().any(is_archived).then(|| c.archive.clone()).flatten();
        // Listed from the index (Windows keeps their folder closed): nothing changes, and only folders open.
        let closed = targets.iter().any(is_closed);
        let fixed = archived.is_some() || closed;
        // Why what changes things is greyed out: the first cause that holds.
        let why_fixed: Option<SharedString> = if archived.is_some() {
            Some(why_archived(c.adds_files))
        } else if closed {
            Some(t!("Windows keeps this folder closed"))
        } else {
            None
        };
        let on_device = targets.iter().find(|e| is_on_device(e));
        let device = on_device.and_then(|e| e.path.to_str()).and_then(device_name);
        let in_reach = !fixed && device.is_none();
        let keeper = targets.iter().find_map(kept_by);
        let kept = fixed || keeper.is_some();
        let why_kept = why_fixed.clone().or_else(|| keeper.map(notices::kept_by));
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
            [a, b] if in_reach && !a.dir && !b.dir => Some(older_first(a, b)),
            _ => None,
        };
        let other_chosen = match (one, c.other_selected.as_slice()) {
            (Some(e), [chosen]) if c.split && !e.dir && in_reach && !same_item(&e.path, &chosen.path) => Some(chosen),
            _ => None,
        };
        let namesake_entry = one.filter(|e| !e.dir && in_reach && c.split).and_then(|e| {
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
            target_paths: OnceCell::new(),
            folders,
            archived,
            closed,
            fixed,
            why_fixed,
            device,
            keeper,
            kept,
            why_kept,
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
            in_shell_menu: OnceCell::new(),
        }
    }

    /// Whether a tool can work on the items where they are: they are in no archive, no closed folder and on no phone.
    fn in_reach(&self) -> bool {
        !self.fixed && self.device.is_none()
    }

    /// Whether another app opens a copy of the item, as it can't reach the item itself.
    fn opens_a_copy(&self) -> bool {
        self.archived.is_some() || self.device.is_some()
    }

    /// The other pane shows a folder that can take items.
    fn other(&self) -> bool {
        self.c.other_folder.is_some()
    }

    /// Whether Windows' own menu takes the items ([`shell_menu_fits`]): asked once, as it looks at each of them.
    fn in_shell_menu(&self) -> bool {
        *self.in_shell_menu.get_or_init(|| shell_menu_fits(self.targets))
    }

    /// The items' paths, for the events that act on the items themselves: one list, which the rows share.
    fn target_paths(&self) -> Arc<[PathBuf]> {
        let all = || self.targets.iter().map(|e| e.path.clone()).collect();
        self.target_paths.get_or_init(all).clone()
    }

    /// The one item is a folder or an archive, which open in place.
    fn browses(&self) -> bool {
        self.one.is_some_and(|e| e.dir || self.opens_as_folder(e))
    }

    /// Whether `e` is an archive that opens like a folder, and not with its app.
    fn opens_as_folder(&self, e: &FileEntry) -> bool {
        is_archive_file(e) && !self.c.archives.in_their_app
    }

    /// The app Windows opens the one item in, when Open hands it to an app and the probe has returned the app's
    /// name. Glint opens folders itself, and archives unless Settings say otherwise, and mounts disk images, a program runs,
    /// a shortcut opens its target (whose app isn't known), and a file in an archive or a closed folder isn't opened where
    /// it is.
    fn opens_in(&self) -> Option<&str> {
        self.one
            .filter(|e| {
                !e.dir
                    && on_disk(e)
                    && !self.opens_as_folder(e)
                    && !is_disk_image(e)
                    && !is_program(&e.name)
                    && !matches!(e.ext(), "lnk" | "url")
            })
            .and(self.c.probed.as_ref())
            .and_then(|probed| probed.opens_with.as_deref())
    }

    /// Everything that is selected is pinned to the sidebar.
    fn pinned(&self) -> bool {
        let is_pinned = |e: &FileEntry| self.c.pinned.contains(&Location::from_path(&e.path));
        self.targets.iter().all(is_pinned)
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
    made(targets, c).finish(&c.data)
}

/// The rows that the menu for `targets` would have if Settings didn't hide them.
pub(super) fn hidden_rows(targets: &[FileEntry], c: &ItemCtx) -> Vec<Node> {
    if targets.is_empty() || targets.iter().any(is_recycled) {
        return Vec::new();
    }
    made(targets, c).hidden(&c.data)
}

/// The rows of the menu for `targets`, none of which is in the Recycle Bin.
fn made(targets: &[FileEntry], c: &ItemCtx) -> Made {
    let f = Facts::new(targets, c);

    // Quick-action icon bar at the top, in Windows 11's order.
    let mut m = Parts::default();
    m.first(MenuRow::Buttons, Node::Strip(f.quick_strip()));
    // The labels' dots, right under the strip; an item that can't be marked has none, nor has a PC with no labels.
    if !f.kept && f.in_reach() && !c.data.labels.is_empty() {
        m.first(MenuRow::Labels, swatches(&f.paths, &c.data));
    }

    f.lead_open_rows(&mut m);
    f.lead_app_rows(&mut m);
    f.custom_rows(&mut m);

    // A section is a heading, the kind's most used rows, and "More … tools" with the rest. A mixed selection
    // gets each kind's section; what can't apply to anything chosen isn't there.
    f.kind_sections(&mut m);
    m.line();

    f.organize_rows(&mut m);
    f.compress_and_compare_rows(&mut m);

    let mut more = Parts::default();
    f.more_file_rows(&mut more);
    f.more_tool_rows(&mut more);
    m.more();
    m.line();

    f.end_rows(&mut m);
    let menu = if targets.iter().all(|e| e.dir) {
        RowMenu::Folders
    } else {
        RowMenu::Files
    };
    Made { menu, main: m, more }
}

/// The row a marks file's menu is given after the rows it leads with: Import marks… from that file.
pub(super) fn import_marks_row(path: &str, name: &str) -> Option<Node> {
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

/// Why what changes things is greyed out in an archive. `adds_files` says that files can be added to it.
pub(super) fn why_archived(adds_files: bool) -> SharedString {
    if adds_files {
        notices::only_added()
    } else {
        t!("Nothing changes inside an archive")
    }
}

/// The note that ends a menu in an archive: why what changes things is greyed out. `adds_files` says that files can be
/// added to it.
pub(super) fn read_only_note(adds_files: bool) -> Node {
    let words = if adds_files {
        notices::only_added()
    } else {
        t!("Read-only: inside an archive")
    };
    Entry::note(words, IconName::PencilOff).node()
}

/// The row that Windows' own menu for `subject` hangs from.
pub(super) fn windows_menu_row(subject: Subject) -> Node {
    Entry::task(t!("Show more options"), IconName::Ellipsis, Task::WindowsMenu(subject)).node()
}

/// In a folder listed from the index: why nothing opens or changes.
pub(super) fn closed_note() -> Node {
    Entry::note(t!("Read-only: Windows keeps this folder closed"), IconName::FolderLock).node()
}

/// The note that ends the menu of a server's shares and of a phone's storages, and of the list of them: why what changes
/// them is greyed out.
pub(super) fn keeper_note(keeper: Keeper<'_>) -> Node {
    let icon = match keeper {
        Keeper::Server(_) => IconName::Server,
        Keeper::Device(_) => IconName::Smartphone,
    };
    Entry::note(notices::list_of(keeper), icon).node()
}

/// Whether Windows' own menu has these: on disk or on a phone (not in an archive or the Recycle Bin), and all
/// in one folder.
pub fn shell_menu_fits(targets: &[FileEntry]) -> bool {
    let Some(first) = targets.first() else { return false };
    let folder = first.path.parent();
    targets.iter().all(in_shell)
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

/// The path of `entry` for the events, which carry paths as text.
fn path_text(entry: &FileEntry) -> String {
    into_text(entry.path.clone())
}
