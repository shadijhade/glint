//! The documents' part of a search inside files, from start to finish. They are read by workers or from memory and
//! matched line by line, until all are read, no more lines are wanted, or a newer search or Stop ends it.

use super::Lines;
use super::cache::{cached, key_of, remember};
use super::walk::walk;
use super::worker::{Reader, WorkerError};
use crate::text_search::text_current;
use crate::{TextMatch, TextSearch};
use glint_model::find::in_any_case;
use glint_model::paths::into_text;
use regex::Regex;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

/// What in a regular expression isn't a character to find: an escape such as `\W` or `\p{Lu}`, a class by its name
/// (`[:upper:]`), the flags or the name of a group, an operator. An escape that is one to find, such as `\.` or
/// `\xA0`, leaves its `\` (`$1`).
static SYNTAX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(\\)(?:[^\w<>]|x[[:xdigit:]]{2}|u[[:xdigit:]]{4}|U[[:xdigit:]]{8}|[xuU]\{[^}]*\})",
        r"|\\(?:[pP][^{]|[pPb]\{[^}]*\}|[bBAzdDsSwW<>])",
        r"|\[:\^?[a-z]+:\]",
        r"|\(\?(?:P?<[^>]*>|[[:alpha:]-]*[:)])",
        r"|\{[\d,]*\}|[\^$.|?*+()\[\]]",
    ))
    .expect("a pattern that compiles")
});

/// The pattern as ripgrep would take it: smart case unless case-sensitive, a literal unless a regular
/// expression, whole words when asked.
///
/// # Errors
///
/// When the query isn't a valid regular expression, or is too large to compile.
pub(crate) fn pattern(search: &TextSearch) -> Result<Regex, regex::Error> {
    let to_find = if search.matching.regex {
        SYNTAX.replace_all(&search.query, "$1")
    } else {
        Cow::from(&search.query)
    };
    // Case is ignored when there is a character to find and none is a capital.
    let any_case = !search.matching.case_sensitive && !to_find.is_empty() && !to_find.contains(char::is_uppercase);
    let body = if search.matching.regex {
        search.query.clone()
    } else if any_case {
        in_any_case(&search.query)
    } else {
        regex::escape(&search.query)
    };
    let body = if search.matching.whole_word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    regex::RegexBuilder::new(&body)
        .case_insensitive(any_case)
        .size_limit(16 << 20)
        .build()
}

/// A document read, and its lines.
struct Document {
    path: PathBuf,
    lines: Arc<Lines>,
}

/// Documents read ahead of the matcher: each holds up to `MAX_TEXT` (32 MiB), so only a few may wait at once.
const READ_AHEAD: usize = 2;

/// The documents read to the matcher, and the matcher's end: a full channel makes the readers wait instead of
/// reading more documents into memory.
fn documents_channel() -> (mpsc::SyncSender<Document>, mpsc::Receiver<Document>) {
    mpsc::sync_channel(READ_AHEAD)
}

/// How many workers read documents at once.
fn readers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4))
}

/// Reads the documents coming from `queue` (from memory, or with up to four workers), sending each to
/// `found` as it's read, until there are no more or the search that holds `ticket` stops. One that can't be read is
/// passed over.
fn read_all(queue: mpsc::Receiver<PathBuf>, ticket: u64, found: &mpsc::SyncSender<Document>) {
    let queue = Mutex::new(queue);
    let workers = readers();
    let next = || loop {
        let received = queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(Duration::from_millis(100));
        match received {
            Ok(path) => return Some(path),
            Err(RecvTimeoutError::Timeout) if text_current(ticket) => {}
            Err(_) => return None,
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let (found, next) = (found.clone(), &next);
            scope.spawn(move || {
                let mut reader: Option<Reader> = None;
                while let Some(path) = next() {
                    if !text_current(ticket) {
                        break;
                    }
                    let key = key_of(&path);
                    if let Some(lines) = key.as_ref().and_then(cached) {
                        let _ = found.send(Document { path, lines });
                        continue;
                    }
                    if reader.is_none() {
                        reader = Reader::start().ok();
                    }
                    let Some(r) = reader.as_mut() else {
                        break;
                    };
                    match r.read(&path, ticket) {
                        Ok(lines) => {
                            let lines = Arc::new(lines);
                            if let Some(key) = key {
                                remember(key, lines.clone());
                            }
                            let _ = found.send(Document { path, lines });
                        }
                        // The worker is gone, or stuck on it: a new one for the next file.
                        Err(WorkerError::Ended) => reader = None,
                        Err(WorkerError::Start(_) | WorkerError::Unread(_)) => {}
                    }
                }
            });
        }
    });
}

/// The lines of a document, each with its number among those at its place: the first line of page 3, the second.
pub(super) fn counted_by_place(lines: &Lines) -> impl Iterator<Item = (usize, &str, &str)> {
    let places = lines.chunk_by(|(one, _), (next, _)| one == next);
    places.flat_map(|lines| {
        let lines = lines.iter().enumerate();
        lines.map(|(i, (label, text))| (i + 1, label.as_str(), text.as_str()))
    })
}

/// A line of a document that matched: its number, the place in the document as its label ("p. 3"; none for a
/// plain text file's line, which the window then shows by its number), and the hits, byte ranges of `text`.
pub(super) fn text_match(path: &Path, line: usize, label: &str, text: &str, spans: &[(usize, usize)]) -> TextMatch {
    TextMatch {
        // A match is the window's, which holds its path as text.
        path: into_text(path),
        text: Some(format!("{text}\n")),
        line_number: Some(line as u64),
        hits: spans.to_vec(),
        first: spans.first().map(|&(start, end)| start..end),
        label: (!label.is_empty()).then(|| label.to_string()),
    }
}

/// The lines of `document` that `pattern` is found in.
fn matching(document: &Document, pattern: &Regex) -> impl Iterator<Item = TextMatch> {
    counted_by_place(&document.lines).filter_map(|(line, label, text)| {
        let spans: Vec<_> = pattern.find_iter(text).map(|m| (m.start(), m.end())).collect();
        (!spans.is_empty()).then(|| text_match(&document.path, line, label, text, &spans))
    })
}

/// Reads the documents under `roots` that `request` asks for, and sends each line that `pattern` is found in to `found`,
/// until all are read, nobody listens anymore, or the search, which holds `ticket`, stops.
pub(crate) fn search(
    ticket: u64,
    roots: &[String],
    request: &TextSearch,
    pattern: &Regex,
    found: &mpsc::SyncSender<Vec<TextMatch>>,
) {
    let (paths, queue) = mpsc::sync_channel(256);
    let (read, documents) = documents_channel();
    std::thread::scope(|scope| {
        scope.spawn(move || walk(roots, request, ticket, &paths));
        scope.spawn(move || read_all(queue, ticket, &read));
        for document in documents {
            let unheard = |line| found.send(vec![line]).is_err();
            if !text_current(ticket) || matching(&document, pattern).any(unheard) {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_search::{SEARCH_TEST, next_ticket};

    /// A document whose text is in the cache, so reading it starts no worker.
    fn cached_document(dir: &Path, number: usize) -> PathBuf {
        let path = dir.join(format!("doc{number}.txt"));
        std::fs::write(&path, format!("text {number}")).unwrap();
        remember(
            key_of(&path).unwrap(),
            Arc::new(vec![("line 1".to_string(), format!("text {number}"))]),
        );
        path
    }

    /// A matcher slower than the readers has only `READ_AHEAD` documents waiting: the readers wait on the
    /// channel instead of reading every document into memory (each holds up to 32 MiB).
    #[test]
    fn a_slow_matcher_does_not_let_every_document_wait_in_memory() {
        let _alone = SEARCH_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("glint-doctext-ahead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (paths, queue) = mpsc::sync_channel(64);
        for number in 0..readers() * 4 + 4 {
            paths.send(cached_document(&dir, number)).unwrap();
        }
        drop(paths);
        let (found, documents) = documents_channel();
        let (done, finished) = mpsc::channel();
        let ten = Duration::from_secs(10);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                read_all(queue, next_ticket(), &found);
                let _ = done.send(());
            });
            // A document at a time, as the matcher takes them: the readers keep the channel full.
            for _ in 0..readers() {
                documents.recv_timeout(ten).expect("a document");
            }
            assert!(
                finished.recv_timeout(Duration::from_millis(300)).is_err(),
                "the readers finished with documents still queued: the channel is unbounded"
            );
            drop(documents);
            finished.recv_timeout(ten).expect("the readers end once nothing reads");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
