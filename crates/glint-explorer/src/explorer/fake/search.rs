//! Searches on the fake disk: what a test hands them and reads back.

use super::{BIN_STORE, FakeDisk, FindCall, State, key};
use crate::explorer::errors::FindError;
use crate::explorer::find_types::{FindEngine, Found, SearchIndex};
use crate::explorer::inside::InsideRequest;
use crate::explorer::types::FindRun;
use glint_model::entries::{FileEntry, attr};
use glint_model::paths::RECYCLE_BIN;

impl FakeDisk {
    /// Hands the next search for exactly `query` to the test: what it sends to the returned sender is what that
    /// search says, whenever the test says it. Without this a search looks through the fake folders.
    #[must_use]
    pub fn live_find(&self, query: &str) -> async_channel::Sender<Found> {
        let (sender, stream) = async_channel::unbounded();
        self.state.borrow_mut().live_finds.insert(query.to_string(), stream);
        sender
    }

    /// Every search started so far.
    #[must_use]
    pub fn finds(&self) -> Vec<FindCall> {
        self.state.borrow().finds.clone()
    }

    /// Every search inside files started so far.
    #[must_use]
    pub fn inside_searches(&self) -> Vec<InsideRequest> {
        self.state.borrow().inside.clone()
    }

    /// How many times the search inside files was told to stop.
    #[must_use]
    pub fn inside_cancels(&self) -> usize {
        self.state.borrow().inside_cancels
    }

    /// Makes the next search inside files fail to start, saying `message`.
    pub fn refuse_next_inside(&self, message: &str) {
        self.state.borrow_mut().inside_error = Some(message.to_string());
    }

    /// Searches inside files stay running until the test says what they found (`Explorer::inside_heard` with the
    /// request's id) and that they ended.
    pub fn live_inside(&self) {
        self.state.borrow_mut().inside_live = true;
    }

    /// The lanes whose search was asked to end.
    #[must_use]
    pub fn cancelled(&self) -> Vec<String> {
        self.state.borrow().cancelled.clone()
    }

    /// Makes the next search refuse its query.
    pub fn refuse_next_find(&self, message: &str) {
        self.state.borrow_mut().find_error = Some(message.to_string());
    }

    /// How instant search stands (`None`: it can't be said).
    pub fn set_search_index(&self, index: Option<SearchIndex>) {
        self.state.borrow_mut().index = index;
    }

    /// How many times instant search was asked how it does.
    #[must_use]
    pub fn index_asked(&self) -> usize {
        self.state.borrow().index_asked
    }

    /// How many times it was asked what the Recycle Bin holds.
    #[must_use]
    pub fn bin_asked(&self) -> usize {
        self.state.borrow().bin_asked
    }
}

/// What fd said when `run` failed, or None when it didn't. The fake's searches fail as fd's do.
#[must_use]
pub fn fd_said(run: &FindRun) -> Option<&str> {
    match run.error.as_deref() {
        Some(FindError::Find(glint_core::find::Error::Fd(said))) => Some(said),
        _ => None,
    }
}

/// A line of a file a search inside files found: `text[start..end]` is the match.
#[must_use]
pub fn inside_match(path: &str, text: &str, line: u64, start: usize, end: usize) -> glint_core::TextMatch {
    glint_core::TextMatch {
        path: path.to_string(),
        text: Some(text.to_string()),
        line_number: Some(line),
        hits: vec![(start, end)],
        first: Some(start..end),
        label: None,
    }
}

/// One of core's events of the search inside files `id`.
#[must_use]
pub fn inside_event(id: &str, said: glint_core::TextSaid) -> glint_core::SearchEvent {
    glint_core::SearchEvent {
        id: id.to_string(),
        said,
    }
}

/// What a search says when the fake walks its folders (fd's way): every entry below the roots whose name has all
/// the query's terms in it, sorted by path, cut at the result limit. The index answers instead when it has the
/// drives.
pub(super) fn walk(state: &State, call: &FindCall) -> Vec<Found> {
    let mut terms: Vec<String> = glint_model::entries::terms(&call.query.to_lowercase());
    // `files:` alone (a flat view) is every file, and no folder.
    let files_only = terms.iter().any(|term| term == "files:");
    terms.retain(|term| term != "files:");
    let covered = state
        .index
        .as_ref()
        .is_some_and(|index| !call.roots.is_empty() && call.roots.iter().all(|root| index.indexed(root)));
    let mut found: Vec<FileEntry> = Vec::new();
    for (folder, listed) in &state.folders {
        let below = |root: &str| {
            let root = key(root);
            *folder == root || folder.starts_with(&format!("{root}\\"))
        };
        if !call.roots.iter().any(|root| below(root))
            || folder.starts_with(&key(RECYCLE_BIN))
            || folder.starts_with(&key(BIN_STORE))
        {
            continue;
        }
        for entry in &listed.entries {
            let skipped = call
                .options
                .exclude
                .iter()
                .any(|name| entry.name.eq_ignore_ascii_case(name));
            let veiled = entry.attrs & attr::HIDDEN != 0 && !call.options.hidden;
            if !(skipped || veiled || files_only && entry.dir)
                && terms.iter().all(|term| entry.lower.contains(term.as_str()))
            {
                found.push(entry.clone());
            }
        }
    }
    found.sort_by(|a, b| a.path.as_os_str().cmp(b.path.as_os_str()));
    let limited = call.options.max_results.is_some_and(|max| found.len() > max);
    if let Some(max) = call.options.max_results {
        found.truncate(max);
    }
    let count = found.len();
    let mut said = vec![Found::Started {
        engine: if covered { FindEngine::Index } else { FindEngine::Fd },
    }];
    if !found.is_empty() {
        said.push(Found::Entries(found));
    }
    said.push(Found::Finished {
        count,
        elapsed: 1.0,
        limited,
        fuzzy: false,
    });
    said
}
