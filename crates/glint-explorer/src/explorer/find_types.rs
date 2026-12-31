//! The types of searching by name: what a search is asked, what it answers, and where instant search stands.
//!
//! The run a tab keeps ([`FindRun`](super::FindRun)) is in `types.rs`; the methods that drive it are in
//! `find.rs`. Nothing here touches GPUI or the disk.

use glint_core::index::{IndexState, VolumeState};
use glint_model::entries::FileEntry;
use glint_model::location::Location;

/// What a search is told besides its words: the settings it follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindOptions {
    /// Include hidden and system files (Settings → Show hidden items).
    pub hidden: bool,
    /// Respect .gitignore and .ignore files (fd's alone: the index doesn't read them).
    pub respect_ignore: bool,
    /// Names or globs to skip (Settings → Find → Folders to skip).
    pub exclude: Vec<String>,
    /// The most results to keep; `None` for no limit.
    pub max_results: Option<usize>,
    /// How the words are matched.
    pub matching: Matching,
}

/// How a search matches its words and orders what it finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Matching {
    /// When nothing matches as typed, the index looks again with typos allowed (fd doesn't).
    pub fuzzy: bool,
    /// The index sends the best `max_results` of every drive's matches, best first.
    pub rank: bool,
    /// Plain words also look in tags and comments (the index says which files it found that way: [`Found::Marked`]).
    pub marks: bool,
}

/// Who answers a search: the index, fd, both, or an archive's own list of entries.
pub use glint_core::find::Engine as FindEngine;

/// One thing a running search says.
#[derive(Debug)]
pub enum Found {
    /// Who answers.
    Started {
        /// The engine that answers.
        engine: FindEngine,
    },
    /// A batch of results, each with its size, date and attributes. Batches add to each other.
    Entries(Vec<FileEntry>),
    /// The paths of the batch that comes next (or came) that were found by a comment or a tag, each with the bits
    /// the index flagged it with (`HIT_BY_COMMENT` 2, `HIT_BY_TAG` 4). Only a search with `marks` says it.
    Marked(Vec<(String, u8)>),
    /// The search failed (fd stopped, instant search stopped partway…). It is the search's last word, and what was
    /// found so far is dropped.
    Error(glint_core::find::Error),
    /// The search ended. `count` is all it found; `limited` says it stopped at the result limit; `fuzzy` says
    /// nothing matched as typed and these are the index's close matches.
    Finished {
        /// How many results the search found.
        count: usize,
        /// Milliseconds the search took.
        elapsed: f64,
        /// True when the search stopped at the result limit.
        limited: bool,
        /// True when nothing matched as typed and the results are the index's close matches.
        fuzzy: bool,
    },
}

/// Whether a search looks inside the files as well as at their names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InsideFiles {
    /// Where that is done unasked (a folder, not a whole drive), when the words are for it.
    #[default]
    Unasked,
    /// Names alone: what is inside the files isn't searched (a search as it is typed, which must answer at once).
    NamesOnly,
    /// What is inside the files too, even where that isn't done unasked (a whole drive).
    Also,
}

/// Searching again more widely than Settings say, once: elsewhere, without the limit, or skipping nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wider {
    /// Search here instead of where the tab is.
    pub scope: Option<Location>,
    /// Keep every result, not only the first `findMaxResults`.
    pub unlimited: bool,
    /// Look in the folders Settings skip, and in what .gitignore files list.
    pub skip_nothing: bool,
    /// Whether what is inside the files is searched too.
    pub inside: InsideFiles,
    /// Every file below the folder, with no words to match (the flat view, Ctrl+B).
    pub flat: bool,
}

/// What a flat view asks the engine: every file (the index answers a filter alone, fd lists every name).
pub(super) const FLAT_QUERY: &str = "files:";

impl Wider {
    /// The same search again where it was run (F5, "Search again").
    #[must_use]
    pub fn in_scope(scope: Location) -> Wider {
        Wider {
            scope: Some(scope),
            ..Default::default()
        }
    }

    /// The flat view of `scope`: every file below it.
    #[must_use]
    pub fn flat_in(scope: Location) -> Wider {
        Wider {
            scope: Some(scope),
            flat: true,
            ..Default::default()
        }
    }

    /// Without the result limit.
    #[must_use]
    pub fn without_limit(mut self) -> Wider {
        self.unlimited = true;
        self
    }

    /// Skipping nothing.
    #[must_use]
    pub fn skipping_nothing(mut self) -> Wider {
        self.skip_nothing = true;
        self
    }

    /// Names alone.
    #[must_use]
    pub fn names_only(mut self) -> Wider {
        self.inside = InsideFiles::NamesOnly;
        self
    }

    /// Inside the files too, wherever the search is.
    #[must_use]
    pub fn inside_too(mut self) -> Wider {
        self.inside = InsideFiles::Also;
        self
    }
}

/// The state of instant search, as a search reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchIndex {
    /// The service runs and answers.
    pub on: bool,
    /// It isn't running, but turning it on would start it (not installed, or stopped).
    pub can_turn_on: bool,
    /// It runs an older build than the app's: until it is updated, fd answers queries with filters or paths.
    pub outdated: bool,
    /// The drives it has read and keeps up, as "C:" (upper case).
    pub ready: Vec<String>,
}

impl SearchIndex {
    /// What the service's state comes to: `service` is the running one's version, and `drives` are the ones it covers
    /// ("C:"), with how far it is with each.
    #[must_use]
    pub fn of<'a>(
        state: IndexState,
        service: Option<&str>,
        drives: impl IntoIterator<Item = (&'a str, VolumeState)>,
    ) -> Self {
        let on = state == IndexState::On;
        Self {
            on,
            can_turn_on: glint_core::index::can_change() && matches!(state, IndexState::Off | IndexState::Stopped),
            outdated: Self::outdated_by(on, service, env!("CARGO_PKG_VERSION")),
            ready: drives
                .into_iter()
                .filter(|(_, state)| *state == VolumeState::Ready)
                .map(|(drive, _)| drive.to_uppercase())
                .collect(),
        }
    }

    /// Whether the index has the drive `path` is on, ready to answer (`indexed`).
    #[must_use]
    pub fn indexed(&self, path: &str) -> bool {
        if !self.on {
            return false;
        }
        // The drive letter and its colon.
        let drive = path.chars().take(2).collect::<String>().to_uppercase();
        self.ready.contains(&drive)
    }

    /// Whether the app's version is newer than the service's. A newer service (from another account's Glint) serves
    /// this app as it is.
    #[must_use]
    pub fn outdated_by(on: bool, service: Option<&str>, app: &str) -> bool {
        on && service.is_some_and(|service| glint_core::index::newer(app, service))
    }
}

/// What searching has to tell the person that is not about one file. The workspace words them with `t!`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindNotice {
    /// `Nothing to search below the Recycle Bin`, with `What you type already narrows what's shown in it.` as its
    /// description: what is in the Recycle Bin isn't in folders to search.
    NothingBelowRecycleBin,
    /// `Folders on {device} can't be searched`, with the same description: Windows alone could look through a phone, one
    /// slow folder after another.
    NothingBelowDevice {
        /// What the phone is called.
        device: String,
    },
    /// `Instant search finds names in milliseconds` (description: `It reads each drive's file table once and keeps up
    /// with every change. Windows asks for administrator approval.`, a "Turn on" button, 15 s): after a search without
    /// the index took over a second, and instant search could be turned on. The model raises it at most once per run of
    /// the app, and whoever words it keeps it to once ever in the saved state.
    OfferInstantSearch,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_is_indexed_when_the_service_runs_and_has_read_it() {
        let index = SearchIndex {
            on: true,
            ready: vec!["C:".into(), "D:".into()],
            ..Default::default()
        };
        assert!(index.indexed("C:\\Users"));
        assert!(index.indexed("d:\\"), "the drive letter is compared in upper case");
        assert!(!index.indexed("E:\\"));
        assert!(
            !SearchIndex { on: false, ..index }.indexed("C:\\"),
            "a stopped service answers nothing"
        );
    }

    #[test]
    fn a_drive_is_ready_once_the_service_has_read_it() {
        let drives = [
            ("c:", VolumeState::Ready),
            ("D:", VolumeState::Scanning),
            ("E:", VolumeState::Error),
            ("F:", VolumeState::Unknown),
        ];
        let index = SearchIndex::of(IndexState::On, Some(env!("CARGO_PKG_VERSION")), drives);
        assert_eq!(
            index,
            SearchIndex {
                on: true,
                ready: vec!["C:".into()],
                ..Default::default()
            }
        );
        assert!(SearchIndex::of(IndexState::On, Some("0.9.5"), drives).outdated);
        for (state, can_turn_on) in [
            (IndexState::Off, true),
            (IndexState::Stopped, true),
            (IndexState::NoAccess, false),
            (IndexState::Untrusted, false),
        ] {
            let index = SearchIndex::of(state, None, []);
            assert_eq!((index.on, index.can_turn_on), (false, can_turn_on), "{state:?}");
        }
    }

    #[test]
    fn a_service_is_outdated_only_when_it_runs_and_is_older_than_the_app() {
        assert!(SearchIndex::outdated_by(true, Some("0.9.5"), "0.10.0"));
        assert!(
            !SearchIndex::outdated_by(true, Some("0.10.0"), "0.9.5"),
            "a newer service serves this app"
        );
        assert!(!SearchIndex::outdated_by(false, Some("0.9.5"), "0.10.0"));
        assert!(!SearchIndex::outdated_by(true, None, "0.10.0"));
        assert!(
            !SearchIndex::outdated_by(true, Some("0.9.5"), "0.10.0-beta"),
            "only releases compare"
        );
    }
}
