//! What the explorer keeps between runs: the last folder, the session (tabs and panes), the visits that rank
//! folders in Ctrl+K, and each folder's own view.
//!
//! [`Memory`] wraps a `glint_model::store::AppState` so that `record_visit` and `set_folder_view` are the model's own
//! tested functions, not copies. Only `last_folder`, `session`, `visits` and `folder_views` are used; the persistence
//! module owns the rest of the `AppState` (settings, pinned folders, remotes…).
//!
//! The app gives the saved state to `Explorer::set_memory` before `Explorer::init_explorer`, and again when the saved
//! visits or folder views change elsewhere. It saves those four parts whenever
//! [`ExplorerEvent::MemoryChanged`](super::ExplorerEvent::MemoryChanged) is raised.

use glint_model::location::{Location, Moves};
use glint_model::rank::Visit;
use glint_model::store::{AppState, FolderView, FolderViewPatch, Session};

/// The saved parts the explorer reads and writes.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    app: AppState,
    /// Changes whenever the visits do (a new value from the whole process, so another memory never has the same).
    visits_version: u64,
}

/// The next [`Memory::visits_version`].
fn next_visits_version() -> u64 {
    // One counter for the process, so that no two memories hand out the same version.
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

impl Memory {
    /// Remembering nothing.
    #[must_use]
    pub fn new() -> Self {
        Memory::default()
    }

    /// Remembering what a loaded `AppState` holds.
    #[must_use]
    pub fn from_app_state(app: AppState) -> Self {
        Memory {
            app,
            visits_version: next_visits_version(),
        }
    }

    /// The whole `AppState`, for saving. Only the four parts above are the explorer's.
    #[must_use]
    pub fn app(&self) -> &AppState {
        &self.app
    }

    /// The folder the app was last in (`lastFolder`): where it opens again with "Last folder" as the start folder.
    #[must_use]
    pub fn last_folder(&self) -> Option<Location> {
        self.app.last_folder.clone()
    }

    /// The tabs and panes the app closed with (`session`).
    #[must_use]
    pub fn session(&self) -> Option<&Session> {
        self.app.session.as_ref()
    }

    /// Folders opened, with how often and how lately, for ranking in the command palette (`visits`).
    pub fn visits(&self) -> impl Iterator<Item = (Location, &Visit)> {
        self.app
            .visits
            .iter()
            .map(|(key, visit)| (Location::from_map_key(key), visit))
    }

    /// Changes whenever [`Memory::visits`] do: what ranks them can tell it has nothing new to rank.
    #[must_use]
    pub fn visits_version(&self) -> u64 {
        self.visits_version
    }

    /// A folder's own view, as last set there (`folderViews`, keyed by the folder in lower case).
    #[must_use]
    pub fn folder_view(&self, folder: &Location) -> Option<&FolderView> {
        self.app.folder_view(folder)
    }

    /// Takes the places kept here along to where the items in `moves` are now. Whether any went.
    pub(super) fn follow(&mut self, moves: &Moves) -> bool {
        let went = self.app.follow(moves);
        if went {
            self.visits_version = next_visits_version();
        }
        went
    }

    pub(super) fn set_last_folder(&mut self, folder: &Location) -> bool {
        if self.app.last_folder.as_ref() == Some(folder) {
            return false;
        }
        self.app.last_folder = Some(folder.clone());
        true
    }

    pub(super) fn set_session(&mut self, session: Session) -> bool {
        if self.app.session.as_ref() == Some(&session) {
            return false;
        }
        self.app.session = Some(session);
        true
    }

    /// When `folder` was last open, in Unix milliseconds.
    pub(super) fn last_open(&self, folder: &Location) -> Option<i64> {
        self.app.visit(folder).map(|visit| visit.last)
    }

    pub(super) fn record_visit(&mut self, folder: &Location, now: i64) {
        self.app.record_visit(folder, now);
        self.visits_version = next_visits_version();
    }

    pub(super) fn end_visit(&mut self, folder: &Location, now: i64) {
        self.app.end_visit(folder, now);
        self.visits_version = next_visits_version();
    }

    pub(super) fn set_folder_view(&mut self, folder: &Location, view: Option<FolderViewPatch>, now: i64) {
        self.app.set_folder_view(folder, view, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::entries::{Sort, SortKey};
    use glint_model::store::ViewMode;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    /// The visit kept for `folder`, if any.
    fn visit_of(memory: &Memory, folder: &Location) -> Option<Visit> {
        memory.visits().find(|(at, _)| at == folder).map(|(_, visit)| *visit)
    }

    #[test]
    fn a_folder_was_last_open_when_it_was_left() {
        let mut memory = Memory::new();
        let a = Location::parse("C:\\a");
        memory.end_visit(&a, 500);
        assert_eq!(memory.last_open(&a), None, "it was never opened");
        memory.record_visit(&a, 1000);
        memory.end_visit(&a, 3000);
        assert_eq!(visit_of(&memory, &a), Some(Visit { count: 1, last: 3000 }));
        assert_eq!(memory.last_open(&a), Some(3000));
    }

    #[test]
    fn visits_and_folder_views_use_the_models_own_rules() {
        let mut memory = Memory::new();
        let a = Location::parse("C:\\a");
        memory.record_visit(&a, 1000);
        memory.record_visit(&a, 2000);
        assert_eq!(visit_of(&memory, &a), Some(Visit { count: 2, last: 2000 }));
        let sort = Sort {
            key: SortKey::Size,
            desc: true,
        };
        memory.set_folder_view(
            &Location::parse("C:\\Photos"),
            Some(FolderViewPatch {
                sort: Some(sort),
                ..Default::default()
            }),
            5,
        );
        // Keyed by the lower-cased path, found by any case.
        assert_eq!(
            memory.folder_view(&Location::parse("c:\\PHOTOS")).and_then(|v| v.sort),
            Some(sort)
        );
        memory.set_folder_view(&Location::parse("C:\\Photos"), None, 6);
        assert!(memory.folder_view(&Location::parse("C:\\Photos")).is_none());
    }

    #[test]
    fn a_folder_whose_name_isnt_valid_unicode_keeps_its_visits_and_view() {
        let units: Vec<u16> = "C:\\dir"
            .encode_utf16()
            .chain([0xDC00])
            .chain("x".encode_utf16())
            .collect();
        let folder = Location::from_path(OsString::from_wide(&units));
        let mut memory = Memory::new();
        memory.record_visit(&folder, 1000);
        assert_eq!(visit_of(&memory, &folder), Some(Visit { count: 1, last: 1000 }));
        memory.set_folder_view(
            &folder,
            Some(FolderViewPatch {
                view: Some(ViewMode::Grid),
                ..Default::default()
            }),
            5,
        );
        assert_eq!(memory.folder_view(&folder).and_then(|v| v.view), Some(ViewMode::Grid));
        // The folder with U+FFFD in its name is another folder.
        let shown = Location::parse("C:\\dir\u{FFFD}x");
        assert_eq!(visit_of(&memory, &shown), None);
        assert!(memory.folder_view(&shown).is_none());
    }

    #[test]
    fn the_visits_version_changes_with_the_visits_and_with_another_memory() {
        let mut memory = Memory::new();
        let first = memory.visits_version();
        let a = Location::parse("C:\\a");
        memory.record_visit(&a, 1000);
        let second = memory.visits_version();
        assert_ne!(first, second);
        assert!(memory.set_last_folder(&a));
        assert_eq!(memory.visits_version(), second, "the last folder isn't a visit");
        assert_ne!(Memory::from_app_state(AppState::default()).visits_version(), second);
    }

    #[test]
    fn last_folder_and_session_report_whether_they_changed() {
        let mut memory = Memory::new();
        let a = Location::parse("C:\\a");
        assert!(memory.set_last_folder(&a));
        assert!(!memory.set_last_folder(&a));
        assert_eq!(memory.last_folder(), Some(a));
        let session = Session::default();
        assert!(memory.set_session(session.clone()));
        assert!(!memory.set_session(session));
    }
}
