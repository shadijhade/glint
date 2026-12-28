//! The documents under a folder that a search reads, less the folders and files it leaves out.

use crate::TextSearch;
use crate::text_search::text_current;
use glint_model::paths::into_text;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Cloud placeholders (`FILE_ATTRIBUTE_OFFLINE` | `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)`: reading one
/// would download it, so the search leaves them.
const ONLINE_ONLY: u32 = 0x0000_1000 | 0x0040_0000;

/// Whether a name matches a pattern with * and ?, ignoring case, as an exclusion does.
pub(super) fn glob(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().flat_map(char::to_lowercase).collect();
    let n: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ni));
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if let Some((s, mark)) = star {
            // The star takes one more character.
            star = Some((s, mark + 1));
            pi = s + 1;
            ni = mark + 1;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// Whether a file of this name is one of these `kinds` (Office's ~$ owner files are none).
pub(super) fn is_document(name: &str, kinds: &[&str]) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    kinds.iter().any(|kind| kind.eq_ignore_ascii_case(ext)) && !name.starts_with("~$")
}

/// The exclusions as a search applies them: exact names (lowercase), and patterns with * or ?, which
/// only folders are matched against.
struct Skips {
    names: std::collections::HashSet<String>,
    patterns: Vec<String>,
}

impl Skips {
    fn of(search: &TextSearch) -> Self {
        let mut skips = Skips {
            names: std::collections::HashSet::default(),
            patterns: Vec::new(),
        };
        if !search.everything {
            for x in search
                .exclusions
                .iter()
                .map(|x| x.trim().to_lowercase())
                .filter(|x| !x.is_empty())
            {
                if x.contains(['*', '?']) {
                    skips.patterns.push(x);
                } else {
                    skips.names.insert(x);
                }
            }
        }
        skips
    }

    fn skip(&self, name: &str, is_dir: bool) -> bool {
        if self.names.is_empty() && (!is_dir || self.patterns.is_empty()) {
            return false;
        }
        let name = name.to_lowercase();
        self.names.contains(&name) || (is_dir && self.patterns.iter().any(|p| glob(p, &name)))
    }
}

/// Sends the documents under `roots` to `paths` as it finds them, not going into links, hidden
/// folders or the excluded ones, unless `everything`. File patterns among the exclusions (*.pdf, there
/// to keep binary files out of text searches) don't apply to documents; their exact names do. Cloud
/// placeholders are left, so the search downloads nothing. Other files cost a name check each. Four
/// threads read folders, as fd does (a single one takes three times as long on a big folder), as long as the search
/// that holds `ticket` is wanted.
pub(super) fn walk(roots: &[String], search: &TextSearch, ticket: u64, paths: &mpsc::SyncSender<PathBuf>) {
    let skips = Skips::of(search);
    let (files, folders): (Vec<PathBuf>, Vec<PathBuf>) =
        roots.iter().map(PathBuf::from).partition(|root| root.is_file());
    for file in files {
        if file
            .file_name()
            .is_some_and(|n| is_document(&into_text(n), &search.documents))
        {
            let _ = paths.send(file);
        }
    }
    // The folders still to read, and how many are being read: the walk is done when both are none.
    let work = Mutex::new((folders, 0usize));
    let changed = std::sync::Condvar::new();
    let next = || {
        let mut work = work.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if !text_current(ticket) {
                return None;
            }
            if let Some(dir) = work.0.pop() {
                work.1 += 1;
                return Some(dir);
            }
            if work.1 == 0 {
                return None;
            }
            work = changed
                .wait_timeout(work, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let (paths, next, skips, work, changed) = (paths.clone(), &next, &skips, &work, &changed);
            scope.spawn(move || {
                while let Some(dir) = next() {
                    let mut subfolders = Vec::new();
                    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                        let Ok(kind) = entry.file_type() else { continue };
                        // Matched against the search's words, which are text.
                        let name = into_text(entry.file_name());
                        let is_dir = kind.is_dir();
                        let read = is_dir || is_document(&name, &search.documents);
                        if kind.is_symlink() || !read || skips.skip(&name, is_dir) {
                            continue;
                        }
                        let attributes = {
                            use std::os::windows::fs::MetadataExt;
                            entry.metadata().map_or(0, |m| m.file_attributes())
                        };
                        if (name.starts_with('.') || attributes & 0x2 != 0) && !(search.hidden || search.everything) {
                            continue;
                        }
                        if is_dir {
                            subfolders.push(entry.path());
                        } else if attributes & ONLINE_ONLY == 0 && paths.send(entry.path()).is_err() {
                            // Nobody reads them anymore: the search stopped.
                            break;
                        }
                    }
                    let mut work = work.lock().unwrap_or_else(PoisonError::into_inner);
                    work.0.extend(subfolders);
                    work.1 -= 1;
                    changed.notify_all();
                }
            });
        }
    });
}
