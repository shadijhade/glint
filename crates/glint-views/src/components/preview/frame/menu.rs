//! The menu of the item shown, the same in the pane and in Quick Look: behind the header's "…", and where the preview
//! is right-clicked or Shift+F10 or the menu key is pressed in it.

use super::{EntryEvent, EntryView, Place};
use crate::clipboard::{self, NotCopied};
use crate::components::menus::{Command, Entry, Node, OpenMenu, Opens, on_disk, show_properties};
use crate::components::preview::more;
use crate::components::preview::previewer::{Copyable, copy_color, copy_text};
use crate::dialogs::xray;
use crate::explorer::{self, Explorer, NavOptions, OpenHow};
use crate::kit::prelude::*;
use crate::{actions, t};
use glint_model::entries::{FileEntry, is_archive_file, is_archived, is_closed, is_off_disk, is_recycled};
use glint_model::location::Location;
use glint_model::paths::{into_text, is_shadow_path};

/// What a row of the menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Action {
    /// Copies what there was to copy in the previewer when the menu opened: a document may let go of its selection at
    /// the press on the row.
    Copy(Copyable),
    /// Selects all the text in it.
    SelectAll,
    /// Saves the sheet it shows as a CSV file.
    SaveCsv,
    /// Looks for words in it.
    Find,
    Open,
    /// Opens it with an app picked in Windows' app picker.
    OpenWith,
    Restore,
    /// Goes to the folder it was deleted from.
    OpenOrigin,
    /// Shows it, or the archive it is in, in File Explorer.
    Reveal,
    CopyPath,
    CopyName,
    XRay,
    /// Windows' own dialog about it.
    Properties,
    /// Shows it larger, or back at its size.
    ToggleMaximize,
    Close,
}

/// What the previewer an item is shown in has for the menu.
#[derive(Default)]
struct Inside {
    copyable: Option<Copyable>,
    /// It can be saved as a CSV file.
    saves_csv: bool,
    /// Words can be looked for in it.
    searched: bool,
}

/// The menu's rows for `entry`, in sections.
fn rows(entry: &FileEntry, place: Place, maximized: bool, inside: Inside) -> Vec<Node> {
    let sections = [
        copy_rows(inside.copyable)
            .into_iter()
            .chain(save_row(inside.saves_csv))
            .collect(),
        open_rows(entry),
        path_rows(entry, place),
        about_rows(entry, place),
        find_row(place, inside.searched)
            .into_iter()
            .chain(box_rows(place, maximized))
            .collect(),
    ];
    sections
        .into_iter()
        .flat_map(|section| section.into_iter().map(Node::Item).chain([Node::Separator]))
        .collect()
}

/// What can be copied out of the previewer itself.
fn copy_rows(copyable: Option<Copyable>) -> Vec<Entry> {
    let Some(copyable) = copyable else {
        return Vec::new();
    };
    if let Copyable::Color(hex) = &copyable {
        let name = t!("Copy {hex}", hex = hex.clone());
        return vec![Entry::pick(name, IconName::Pipette, Action::Copy(copyable))];
    }
    let nothing = copyable == Copyable::Text(SharedString::default());
    let all = (copyable != Copyable::Value)
        .then(|| Entry::pick(t!("Select all"), IconName::ListChecks, Action::SelectAll).hint_of(Command::SelectAll));
    let copy = Entry::pick(t!("Copy"), IconName::Copy, Action::Copy(copyable))
        .hint_of(Command::Copy)
        .disabled(nothing);
    [copy].into_iter().chain(all).collect()
}

/// Saving what it shows as a file of its own.
fn save_row(saves_csv: bool) -> Option<Entry> {
    saves_csv.then(|| Entry::pick(t!("Save as CSV…"), IconName::FileDown, Action::SaveCsv))
}

/// Opening it, or getting it back out of the Recycle Bin.
fn open_rows(entry: &FileEntry) -> Vec<Entry> {
    if is_recycled(entry) {
        let origin = entry.origin.is_some().then(|| {
            Entry::pick(
                t!("Open the folder it was deleted from"),
                IconName::FolderOpen,
                Action::OpenOrigin,
            )
        });
        return [Entry::pick(t!("Restore"), IconName::RotateCcw, Action::Restore)]
            .into_iter()
            .chain(origin)
            .collect();
    }
    let icon = if entry.dir {
        IconName::FolderOpen
    } else if is_archive_file(entry) {
        IconName::FileArchive
    } else {
        IconName::ExternalLink
    };
    let with = can_open_with(entry).then(|| Entry::pick(t!("Open with…"), IconName::AppWindow, Action::OpenWith));
    [Entry::pick(t!("Open"), icon, Action::Open).hint_of(Command::Open)]
        .into_iter()
        .chain(with)
        .collect()
}

/// Whether an app can be picked to open it: a file Windows lets this account read, where apps can open it. Glint opens
/// folders and archives itself, and a previous version as a copy of it.
fn can_open_with(entry: &FileEntry) -> bool {
    // A shadow copy is told by the path's text.
    !entry.dir && !is_archive_file(entry) && !is_closed(entry) && !is_shadow_path(&into_text(entry.path.as_path()))
}

/// Where it is, and what it is called.
fn path_rows(entry: &FileEntry, place: Place) -> Vec<Entry> {
    let name = Entry::pick(t!("Copy name"), IconName::ClipboardType, Action::CopyName);
    if is_recycled(entry) {
        let path = Entry::pick(t!("Copy original path"), IconName::ClipboardCopy, Action::CopyPath);
        return vec![path, name];
    }
    let reveal = if is_archived(entry) {
        t!("Show the archive in File Explorer")
    } else {
        t!("Show in File Explorer")
    };
    let path = Entry::pick(t!("Copy path"), IconName::ClipboardCopy, Action::CopyPath);
    vec![
        Entry::pick(reveal, IconName::FolderSearch, Action::Reveal),
        with_the_lists_key(path, Command::CopyPath, place),
        name,
    ]
}

/// What there is to know about it. X-Ray reads the file, and Windows' dialog is about items on a disk.
fn about_rows(entry: &FileEntry, place: Place) -> Vec<Entry> {
    let mut rows = Vec::new();
    if !entry.dir && on_disk(entry) {
        rows.push(Entry::pick(
            t!("File X-Ray"),
            IconName::FingerprintPattern,
            Action::XRay,
        ));
    }
    if !is_archived(entry) && !is_recycled(entry) {
        let row = Entry::pick(t!("Properties"), IconName::Info, Action::Properties);
        rows.push(with_the_lists_key(row, Command::Properties, place));
    }
    rows
}

/// Looking for words in it. The key searches the folder while the list beside it has the keyboard, so the pane's menu
/// doesn't name it.
fn find_row(place: Place, searched: bool) -> Option<Entry> {
    let row = searched.then(|| Entry::pick(t!("Find"), IconName::Search, Action::Find))?;
    Some(match place {
        Place::Pane => row,
        Place::QuickLook => row.key_of(&actions::FindInPreview),
    })
}

/// The size it is shown at: the pane's larger one is Quick Look.
fn box_rows(place: Place, maximized: bool) -> Vec<Entry> {
    if place == Place::Pane {
        let larger = Entry::pick(t!("Quick Look"), IconName::Eye, Action::ToggleMaximize);
        return vec![larger.hint_of(Command::QuickLook)];
    }
    let size = if maximized {
        Entry::pick(t!("Restore size"), IconName::Minimize2, Action::ToggleMaximize)
    } else {
        Entry::pick(t!("Maximize preview"), IconName::Maximize2, Action::ToggleMaximize)
    };
    vec![
        size,
        Entry::pick(t!("Close"), IconName::X, Action::Close).hint_of(Command::QuickLook),
    ]
}

/// `row` with the key `command` has in the list of files, which Quick Look is over.
fn with_the_lists_key(row: Entry, command: Command, place: Place) -> Entry {
    match place {
        Place::Pane => row.hint_of(command),
        Place::QuickLook => row,
    }
}

impl EntryView {
    /// Opens the menu at `at`, from where it `opens`.
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, opens: Opens, window: &mut Window, cx: &mut Context<Self>) {
        let inside = Inside {
            copyable: self.built.previewer.copyable(window, cx),
            saves_csv: self.built.previewer.saves_csv(cx),
            searched: self.built.previewer.searched(cx).is_some(),
        };
        let rows = rows(&self.entry, self.place, self.maximized, inside);
        self.menu = more::open(
            rows,
            t!("More actions"),
            at,
            opens,
            window,
            cx,
            |this: &mut Self, action, window, cx| {
                this.menu = None;
                cx.notify();
                if let Some(action) = action {
                    this.act(action, window, cx);
                }
            },
        );
        cx.notify();
    }

    /// Opens the menu over the preview, for a key.
    pub fn open_menu_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu(more::inside(self.body.get()), Opens::Down, window, cx);
    }

    /// Copies what is selected in the preview, as the menu's Copy does. Returns whether there was something.
    pub fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.built.previewer.copyable(window, cx) {
            // A color is only under the pointer.
            None | Some(Copyable::Color(_)) => false,
            Some(Copyable::Text(text)) if text.is_empty() => false,
            Some(selected) => {
                self.act(Action::Copy(selected), window, cx);
                true
            }
        }
    }

    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Copy(Copyable::Text(text)) => copy_text(&text, window, cx),
            Action::Copy(Copyable::Unread | Copyable::Value) => self.built.previewer.copy_unread(window, cx),
            Action::Copy(Copyable::Color(hex)) => copy_color(&hex, window, cx),
            Action::SelectAll => self.built.previewer.select_all(window, cx),
            Action::SaveCsv => self.built.previewer.save_csv(window, cx),
            Action::Find => {
                self.find(window, cx);
            }
            Action::Open => self.open(cx),
            Action::OpenWith => self.open_with(cx),
            Action::Restore => self.restore(cx),
            Action::OpenOrigin => self.open_origin(cx),
            Action::Reveal => self.reveal(cx),
            Action::CopyPath => {
                let path = self.entry.original_path().unwrap_or_else(|| self.entry.path.clone());
                clipboard::copy_paths(&[into_text(path)], window, cx);
            }
            Action::CopyName => self.copy_name(window, cx),
            // The X-ray reads the file by its path as text.
            Action::XRay => xray::open(window, cx, into_text(self.entry.path.clone())),
            Action::Properties => show_properties(vec![self.entry.path.clone()], window, cx),
            Action::ToggleMaximize => cx.emit(EntryEvent::ToggleMaximize),
            Action::Close => cx.emit(EntryEvent::Close),
        }
    }

    /// Opens it as a double-click on its row does. Quick Look closes, as it would be over what opens. An item in the
    /// Recycle Bin is only looked at.
    pub fn open(&self, cx: &mut Context<Self>) {
        if is_recycled(&self.entry) {
            return;
        }
        explorer::explorer(cx).update(cx, |explorer, cx| explorer.open_entry(&self.entry, cx).detach());
        cx.emit(EntryEvent::Close);
    }

    fn open_with(&self, cx: &mut Context<Self>) {
        explorer::explorer(cx).update(cx, |explorer, cx| {
            if is_off_disk(&self.entry) {
                Explorer::open_archived_with(&self.entry, OpenHow::Picker, cx).detach();
            } else {
                explorer.open_on_disk(&self.entry.path, &OpenHow::Picker, cx).detach();
            }
        });
    }

    /// Puts it back where it was deleted from.
    pub(super) fn restore(&self, cx: &mut Context<Self>) {
        let entries = std::slice::from_ref(&self.entry);
        explorer::explorer(cx).update(cx, |_, cx| Explorer::restore_recycled(entries, cx).detach());
    }

    fn open_origin(&self, cx: &mut Context<Self>) {
        let Some(origin) = self.entry.origin.clone() else {
            return;
        };
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer
                .navigate_task(Location::from_path(origin), NavOptions::default(), cx)
                .detach();
        });
        cx.emit(EntryEvent::Close);
    }

    /// Shows it in File Explorer: for an item in an archive, the archive.
    fn reveal(&self, cx: &mut Context<Self>) {
        let outer = self.outer(cx);
        explorer::explorer(cx).update(cx, |explorer, cx| {
            let archive = explorer.archive_of(None).filter(|_| is_archived(&self.entry));
            let outer = outer.or_else(|| archive.map(|archive| archive.outer.clone()));
            let shown = outer.unwrap_or_else(|| self.entry.path.clone());
            explorer.reveal_in_file_explorer(vec![shown], cx).detach();
        });
    }

    fn copy_name(&self, window: &mut Window, cx: &mut Context<Self>) {
        let notice = match clipboard::copy_text(cx, self.entry.name.clone()) {
            Ok(()) => Notification::success(t!("Copied the name")),
            Err(NotCopied) => clipboard::not_copied(t!("Couldn't copy the name")),
        };
        window.push_notification(notice, cx);
    }

    /// The menu while it is open, in a layer over the window.
    pub(super) fn menu_layer(&self) -> Option<impl IntoElement + use<>> {
        self.menu.as_ref().map(OpenMenu::layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::menus::visible_items;
    use crate::explorer::fake::{file, folder};
    use glint_model::entries::attr;

    /// What the menu offers for `entry`, a dash between its sections.
    fn offered(entry: &FileEntry, place: Place) -> Vec<String> {
        offered_with(entry, place, Inside::default())
    }

    /// [`offered`], with what the previewer has of its own.
    fn offered_with(entry: &FileEntry, place: Place, inside: Inside) -> Vec<String> {
        let rows = visible_items(rows(entry, place, false, inside));
        rows.iter()
            .map(|row| match row {
                Node::Item(entry) => entry.label.to_string(),
                _ => "—".to_owned(),
            })
            .collect()
    }

    fn with(attrs: u32, entry: FileEntry) -> FileEntry {
        FileEntry { attrs, ..entry }
    }

    #[test]
    fn each_kind_of_item_is_offered_what_can_be_done_with_it() {
        const DIR: &str = r"C:\x";
        let cases = [
            (
                file(DIR, "a.txt", 1, 1),
                "Open, Open with…, —, Show in File Explorer, Copy path, Copy name, —, File X-Ray, Properties",
            ),
            (
                folder(DIR, "sub"),
                "Open, —, Show in File Explorer, Copy path, Copy name, —, Properties",
            ),
            // Glint opens an archive itself.
            (
                file(DIR, "a.zip", 1, 1),
                "Open, —, Show in File Explorer, Copy path, Copy name, —, File X-Ray, Properties",
            ),
            (
                with(attr::IN_ARCHIVE, file(DIR, "a.txt", 1, 1)),
                "Open, Open with…, —, Show the archive in File Explorer, Copy path, Copy name",
            ),
            (
                with(attr::CLOSED, file(DIR, "a.txt", 1, 1)),
                "Open, —, Show in File Explorer, Copy path, Copy name, —, Properties",
            ),
            (
                with(attr::RECYCLED, file(DIR, "a.txt", 1, 1)),
                "Restore, —, Copy original path, Copy name",
            ),
            (
                FileEntry {
                    origin: Some(r"C:\old".into()),
                    ..with(attr::RECYCLED, file(DIR, "a.txt", 1, 1))
                },
                "Restore, Open the folder it was deleted from, —, Copy original path, Copy name",
            ),
            // A previous version can only be opened as a copy of it.
            (
                file(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7\x", "a.txt", 1, 1),
                "Open, —, Show in File Explorer, Copy path, Copy name, —, File X-Ray, Properties",
            ),
        ];
        for (entry, wanted) in cases {
            let beside = offered(&entry, Place::Pane).join(", ");
            assert_eq!(beside, format!("{wanted}, —, Quick Look"), "{entry:?}");
            let looked = offered(&entry, Place::QuickLook).join(", ");
            assert_eq!(looked, format!("{wanted}, —, Maximize preview, Close"), "{entry:?}");
        }
    }

    #[test]
    fn what_the_previewer_has_of_its_own_comes_first() {
        let book = file(r"C:\x", "a.xlsx", 1, 1);
        let first = |copyable, saves_csv| {
            let inside = Inside {
                copyable,
                saves_csv,
                searched: false,
            };
            let mut rows = offered_with(&book, Place::Pane, inside);
            rows.truncate(rows.iter().position(|row| row == "Open").expect("it can be opened"));
            rows.join(", ")
        };
        assert_eq!(first(None, false), "");
        // A sheet with the keyboard elsewhere, and with cells selected.
        assert_eq!(first(None, true), "Save as CSV…, —");
        assert_eq!(first(Some(Copyable::Unread), true), "Copy, Select all, Save as CSV…, —");
        assert_eq!(first(Some(Copyable::Unread), false), "Copy, Select all, —");
        assert_eq!(first(Some(Copyable::Value), false), "Copy, —");
    }

    #[test]
    fn the_keys_of_the_list_are_shown_only_beside_the_list() {
        let keys = |place| {
            let inside = Inside {
                searched: true,
                ..Inside::default()
            };
            let rows = rows(&file(r"C:\x", "a.txt", 1, 1), place, false, inside);
            let hinted = rows.iter().filter_map(|row| match row {
                Node::Item(entry) => Some((entry.label.to_string(), entry.hint.clone()?.to_string())),
                _ => None,
            });
            hinted.collect::<Vec<_>>()
        };
        let key = |label: &str, key: &str| (label.to_owned(), key.to_owned());
        assert_eq!(
            keys(Place::Pane),
            [
                key("Open", "Enter"),
                key("Copy path", "Ctrl+Shift+C"),
                key("Properties", "Alt+Enter"),
                key("Quick Look", "Space")
            ]
        );
        assert_eq!(
            keys(Place::QuickLook),
            [key("Open", "Enter"), key("Find", "Ctrl+F"), key("Close", "Space")]
        );
    }
}
