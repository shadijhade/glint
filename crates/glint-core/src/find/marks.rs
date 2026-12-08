//! The marks a search asks for, read for what fd finds and for what only the ledger knows of.

use crate::fsx::{Entry, entry_for_path};
use glint_model::marks::{Beside, Line, Marks, Wanted, tidy};
use glint_model::paths::path_key;
use shadui_index::query::NameMatcher;
use std::collections::{HashMap, HashSet};
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// What a search with marks terms asks of each item: the filter, every folder's `.glint-marks` read once for
/// the whole search (four threads share them), and the ledger as it was when the search began.
pub(super) struct MarkedBy {
    wanted: Wanted,
    folders: Mutex<HashMap<String, Arc<OnceLock<Option<Beside>>>>>,
    /// By path as `path_key` makes it.
    ledger: HashMap<String, Line>,
    #[cfg(test)]
    pub(super) sidecar_reads: AtomicUsize,
}

impl MarkedBy {
    pub(super) fn new(wanted: Wanted) -> Self {
        let lines = crate::marks::ledger::shared()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lines()
            .cloned()
            .collect();
        Self::with(wanted, lines)
    }

    pub(super) fn with(wanted: Wanted, lines: Vec<Line>) -> Self {
        let ledger = lines.into_iter().map(|line| (path_key(&line.name), line)).collect();
        MarkedBy {
            wanted,
            folders: Mutex::new(HashMap::new()),
            ledger,
            #[cfg(test)]
            sidecar_reads: AtomicUsize::new(0),
        }
    }

    /// The folder's sidecar: read by whichever thread asks first, while the others asking for it wait.
    fn sidecar(&self, folder: &Path) -> Arc<OnceLock<Option<Beside>>> {
        let key = folder.to_string_lossy().to_lowercase();
        let cell = self
            .folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_default()
            .clone();
        cell.get_or_init(|| {
            #[cfg(test)]
            self.sidecar_reads.fetch_add(1, Ordering::SeqCst);
            crate::marks::beside::read(folder)
        });
        cell
    }

    /// An item's marks, from the first home that has any (as `marks::read` does).
    fn marks(&self, path: &str) -> Marks {
        if let Some(marks) = crate::marks::streams::read(Path::new(path)) {
            return tidy(&marks);
        }
        let item = Path::new(path.trim_end_matches(['\\', '/']));
        if let (Some(folder), Some(name)) = (item.parent().filter(|f| !f.as_os_str().is_empty()), item.file_name()) {
            let side = self.sidecar(folder);
            let name = name.to_string_lossy();
            if let Some(line) = side
                .get()
                .and_then(Option::as_ref)
                .and_then(|b| crate::marks::beside::line(b, &name))
                .filter(|l| !l.marks.is_empty())
            {
                return tidy(&line.marks);
            }
        }
        self.ledger
            .get(&path_key(path))
            .filter(|l| !l.marks.is_empty())
            .map(|l| tidy(&l.marks))
            .unwrap_or_default()
    }

    pub(super) fn accepts(&self, path: &str) -> bool {
        self.wanted.accepts(&self.marks(path))
    }

    /// The ledger's items under `roots` that the filter wants and whose names hold `names`, which
    /// `seen` (keyed by `path_key`) doesn't have yet: what fd can't see.
    pub(super) fn ledger_adds(&self, roots: &[String], names: &[String], seen: &HashSet<String>) -> Vec<Entry> {
        let matcher = NameMatcher::from_terms(names.to_vec());
        let roots: Vec<String> = roots.iter().map(|r| path_key(r)).collect();
        let mut found: Vec<Entry> = Vec::new();
        for (key, line) in &self.ledger {
            let under = roots
                .iter()
                .filter_map(|root| key.strip_prefix(root.as_str()))
                .any(|below| below.starts_with(['\\', '/']));
            let marks = tidy(&line.marks);
            if !under || seen.contains(key) || marks.is_empty() || !self.wanted.accepts(&marks) {
                continue;
            }
            let path = line.name.trim_end_matches(['\\', '/']);
            let name = Path::new(path)
                .file_name()
                .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
            let lower = name.to_lowercase();
            let folded = (!name.is_ascii()).then_some(lower.as_bytes());
            if matcher.matches_in(name.as_bytes(), folded, key.as_bytes()) {
                found.push(entry_for_path(Path::new(path), false));
            }
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        found
    }
}
