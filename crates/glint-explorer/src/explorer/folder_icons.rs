//! The icons that folders were given in Windows ([`FolderIcon`]). Each folder that is drawn is asked for its own in the
//! background, once, and again when it can have another one: somebody is back at the window, pressed F5 or plugged in a
//! drive, or the folder's listing says that it changed. Until the answer is there, a folder keeps the look it has.

use super::model::Explorer;
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::thumbs::{FolderIcon, folder_icon};
use glint_model::entries::{FileEntry, attr};
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use gpui_kit::{App, Context};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How many folders are remembered. No window shows as many: past it, all of them are asked again as they are drawn.
const MOST: usize = 10_000;

/// How far a look for a folder's icon may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// The folder is only named somewhere, such as in the sidebar: not over the network, and no disk is woken for it.
    Near,
    /// The folder it is in was just listed: wherever that is.
    Anywhere,
}

/// What is known of folders' icons.
#[derive(Default)]
pub(super) struct FolderIcons {
    known: RefCell<HashMap<PathBuf, Known>>,
    /// Goes up when any folder can have got another icon.
    round: Cell<u32>,
}

/// What is known of one folder's icon.
struct Known {
    icon: Option<Rc<FolderIcon>>,
    asked: Asked,
}

/// How a folder was asked for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Asked {
    round: u32,
    reach: Reach,
    /// When the folder was changed last, as its listing says; 0 where there is none.
    modified: i64,
}

impl Asked {
    /// Whether what was found then doesn't answer `now`.
    fn is_outdated_by(self, now: Self) -> bool {
        self.round != now.round || self.reach < now.reach || self.modified < now.modified
    }
}

impl FolderIcons {
    /// Has every folder asked again as it is drawn.
    pub(super) fn look_again(&self) {
        self.round.set(self.round.get().wrapping_add(1));
    }

    /// The icon that is known of `folder`, and how it is to be asked for one, unless it was.
    fn known(&self, folder: &Path, reach: Reach, modified: i64) -> (Option<Rc<FolderIcon>>, Option<Asked>) {
        let now = Asked {
            round: self.round.get(),
            reach,
            modified,
        };
        let mut known = self.known.borrow_mut();
        if let Some(known) = known.get_mut(folder) {
            let outdated = known.asked.is_outdated_by(now);
            if outdated {
                known.asked = Asked {
                    modified: modified.max(known.asked.modified),
                    ..now
                };
            }
            return (known.icon.clone(), outdated.then_some(known.asked));
        }
        if known.len() >= MOST {
            known.clear();
        }
        known.insert(folder.to_path_buf(), Known { icon: None, asked: now });
        (None, Some(now))
    }

    /// Keeps what was found for `folder` when it was asked as `asked` says, unless it was asked anew since. Says whether
    /// that is another icon.
    fn found(&self, folder: &Path, asked: Asked, icon: Option<FolderIcon>) -> bool {
        let mut known = self.known.borrow_mut();
        let Some(known) = known.get_mut(folder).filter(|known| known.asked == asked) else {
            return false;
        };
        let changed = known.icon.as_deref() != icon.as_ref();
        if changed {
            known.icon = icon.map(Rc::new);
        }
        changed
    }
}

impl Explorer {
    /// Keeps `change`, which the person just made to a folder's icon, for Ctrl+Z, and shows it.
    pub fn remember_icon(&mut self, change: folder_icon::Change, cx: &mut Context<Self>) {
        let name = base_name(&into_text(change.folder())).to_owned();
        self.remember_undo(UndoWhat::FolderIcon(name), UndoAction::FolderIcon(change), cx);
        self.show_icons_anew(cx);
    }

    /// Has every folder on screen asked again for its icon.
    pub(super) fn show_icons_anew(&self, cx: &mut App) {
        self.folder_icons.look_again();
        cx.refresh_windows();
    }

    /// The icon that `folder`, an item of a listing, was given in Windows, as far as it is known. It is asked for when it
    /// isn't, or can be another by now, and the windows are drawn again if it is.
    #[must_use]
    pub fn icon_of(&self, folder: &FileEntry, cx: &App) -> Option<Rc<FolderIcon>> {
        const ELSEWHERE: u32 = attr::LINK | attr::IN_ARCHIVE | attr::ON_DEVICE | attr::CLOSED | attr::ONLINE_ONLY;
        // Windows shows the icons of these only, so nothing is read for the others.
        let can_have_one = folder.dir && folder.attrs & (attr::READONLY | attr::SYSTEM) != 0;
        if !can_have_one || folder.attrs & ELSEWHERE != 0 {
            return None;
        }
        self.icon(&folder.path, Reach::Anywhere, folder.modified, cx)
    }

    /// [`Explorer::icon_of`] for the folder at `place`, which is only named where it is drawn.
    #[must_use]
    pub fn icon_at(&self, place: &Location, cx: &App) -> Option<Rc<FolderIcon>> {
        match place {
            Location::Disk(path) => self.icon(path, Reach::Near, 0, cx),
            Location::Archive { .. } | Location::Device(_) | Location::Place(_) => None,
        }
    }

    fn icon(&self, folder: &Path, reach: Reach, modified: i64, cx: &App) -> Option<Rc<FolderIcon>> {
        let (icon, asked) = self.folder_icons.known(folder, reach, modified);
        if let Some(asked) = asked {
            let finding = self.source.folder_icon(folder, reach);
            let (icons, folder) = (Rc::downgrade(&self.folder_icons), folder.to_path_buf());
            cx.spawn(async move |cx| {
                // One that can't be read now keeps the icon it had.
                let Ok(icon) = finding.await else { return };
                if icons.upgrade().is_some_and(|icons| icons.found(&folder, asked, icon)) {
                    cx.update(App::refresh_windows);
                }
            })
            .detach();
        }
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{FakeDisk, explorer_on_disk, folder};
    use crate::testing;
    use glint_model::paths::{RECYCLE_BIN, THIS_PC};
    use gpui_kit::{Entity, TestAppContext};

    const WORK: &str = "C:\\x\\Work";

    struct Rig {
        explorer: Entity<Explorer>,
        disk: FakeDisk,
    }

    impl Rig {
        fn new(cx: &mut TestAppContext) -> Self {
            let (explorer, disk, _) = explorer_on_disk(cx);
            Self { explorer, disk }
        }

        /// The icon that is drawn for `entry` once whatever was asked has been answered.
        fn shown(&self, entry: &FileEntry, cx: &mut TestAppContext) -> Option<FolderIcon> {
            let icon = |cx: &TestAppContext| self.explorer.read_with(cx, |e, cx| e.icon_of(entry, cx));
            icon(cx);
            cx.run_until_parked();
            icon(cx).as_deref().cloned()
        }

        /// [`Rig::shown`] for a view that only names the folder.
        fn shown_at(&self, place: &Location, cx: &mut TestAppContext) -> Option<FolderIcon> {
            let icon = |cx: &TestAppContext| self.explorer.read_with(cx, |e, cx| e.icon_at(place, cx));
            icon(cx);
            cx.run_until_parked();
            icon(cx).as_deref().cloned()
        }
    }

    /// The folder [`WORK`] as its listing has it, changed last at `modified`.
    fn work(modified: i64) -> FileEntry {
        let mut entry = folder("C:\\x", "Work");
        entry.attrs |= attr::READONLY;
        entry.modified = modified;
        entry
    }

    fn numbered(index: i32) -> FolderIcon {
        FolderIcon::in_file("C:\\icons.dll", index)
    }

    #[gpui_kit::test]
    fn a_folder_is_asked_for_its_icon_once_and_again_when_it_can_have_another(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = Rig::new(cx);
        let place = Location::Disk(WORK.into());
        rig.disk.give_icon(WORK, Some(numbered(1)));
        assert_eq!(rig.shown(&work(1), cx), Some(numbered(1)));
        assert_eq!(rig.disk.take_icons_asked(), [(WORK.into(), Reach::Anywhere)]);
        assert_eq!(
            rig.shown_at(&place, cx),
            Some(numbered(1)),
            "what is known holds wherever it's drawn"
        );
        assert_eq!(rig.disk.take_icons_asked(), []);

        rig.disk.give_icon(WORK, Some(numbered(2)));
        assert_eq!(
            rig.shown(&work(1), cx),
            Some(numbered(1)),
            "nothing says that it changed"
        );
        assert_eq!(
            rig.shown(&work(2), cx),
            Some(numbered(2)),
            "it was listed again, and had changed"
        );
        assert_eq!(
            rig.shown(&work(1), cx),
            Some(numbered(2)),
            "an older listing says nothing new"
        );
        assert_eq!(rig.disk.take_icons_asked().len(), 1);

        // Somebody was elsewhere and is back at the window.
        rig.disk.give_icon(WORK, None);
        rig.explorer.update(cx, Explorer::look_again);
        assert_eq!(rig.shown_at(&place, cx), None);
        assert_eq!(rig.disk.take_icons_asked(), [(WORK.into(), Reach::Near)]);
        assert_eq!(rig.shown(&work(1), cx), None);
        assert_eq!(
            rig.disk.take_icons_asked(),
            [(WORK.into(), Reach::Anywhere)],
            "a look that went less far can have missed it"
        );
    }

    #[gpui_kit::test]
    fn only_a_folder_that_windows_shows_an_icon_for_is_asked(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = Rig::new(cx);
        rig.disk.give_icon(WORK, Some(numbered(1)));
        let marked = |marks: u32| {
            let mut entry = folder("C:\\x", "Work");
            entry.attrs |= marks;
            entry
        };
        for marks in [
            0,
            attr::HIDDEN,
            attr::READONLY | attr::LINK,
            attr::READONLY | attr::ONLINE_ONLY,
            attr::READONLY | attr::IN_ARCHIVE,
            attr::READONLY | attr::CLOSED,
        ] {
            assert_eq!(rig.shown(&marked(marks), cx), None, "{marks:#x}");
        }
        let mut file = work(1);
        file.dir = false;
        assert_eq!(rig.shown(&file, cx), None);
        for place in ["C:\\x\\a.zip\\Work", RECYCLE_BIN, THIS_PC] {
            assert_eq!(rig.shown_at(&Location::parse(place), cx), None, "{place}");
        }
        assert_eq!(rig.disk.take_icons_asked(), []);
        assert_eq!(rig.shown(&marked(attr::SYSTEM), cx), Some(numbered(1)));
    }

    #[gpui_kit::test]
    fn a_folder_that_does_not_answer_keeps_the_icon_it_had(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = Rig::new(cx);
        rig.disk.give_icon(WORK, Some(numbered(1)));
        assert_eq!(rig.shown(&work(1), cx), Some(numbered(1)));
        rig.disk.set_away(Some("C:\\x"));
        rig.explorer.update(cx, Explorer::look_again);
        assert_eq!(rig.shown(&work(1), cx), Some(numbered(1)));
        let _ = rig.disk.take_icons_asked();
        assert_eq!(rig.shown(&work(1), cx), Some(numbered(1)));
        assert_eq!(rig.disk.take_icons_asked(), [], "it isn't asked with every frame");
    }

    #[gpui_kit::test]
    fn an_answer_that_a_newer_question_overtook_is_dropped(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = Rig::new(cx);
        rig.disk.give_icon(WORK, Some(numbered(1)));
        let gate = rig.disk.hold(WORK);
        assert_eq!(rig.shown(&work(1), cx), None);
        rig.disk.give_icon(WORK, Some(numbered(2)));
        assert_eq!(rig.shown(&work(2), cx), None);
        drop(gate);
        cx.run_until_parked();
        assert_eq!(rig.shown(&work(2), cx), Some(numbered(2)));
    }

    #[gpui_kit::test]
    fn f5_and_another_drive_have_the_icons_looked_at_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = Rig::new(cx);
        rig.shown(&work(1), cx);
        let _ = rig.disk.take_icons_asked();
        rig.explorer.update(cx, |e, cx| drop(e.refresh(cx)));
        rig.shown(&work(1), cx);
        assert_eq!(rig.disk.take_icons_asked().len(), 1);
        rig.explorer.update(cx, Explorer::refresh_drives).detach();
        cx.run_until_parked();
        rig.shown(&work(1), cx);
        assert_eq!(rig.disk.take_icons_asked().len(), 1);
    }
}
