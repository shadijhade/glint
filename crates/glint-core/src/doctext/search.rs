//! A Documents search from start to finish. Its documents are read by workers or from memory and matched line by
//! line, until all are read, enough lines match, or a newer search or Stop ends it.

use super::Lines;
use super::cache::{cached, key_of, remember};
use super::walk::walk;
use super::worker::{Reader, WorkerError};
use glint_model::find::in_any_case;
use glint_model::paths::into_text;
use glint_model::store::MatchOptions;
use regex::Regex;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A Documents search as Text mode asks for it.
#[derive(Debug, Clone)]
pub struct DocSearch {
    /// The text to find. A regular expression only when `matching.regex` is set.
    pub query: String,
    /// The folder to search.
    pub path: String,
    /// Case, whole-word and regular-expression switches.
    pub matching: MatchOptions,
    /// Globs of files and folders to leave out. Ignored when `everything` is set.
    pub exclusions: Vec<String>,
    /// Hidden files and folders too, less the exclusions.
    pub hidden: bool,
    /// Searching again without skipping anything, so hidden files, what .gitignore files list and the exclusions count
    /// too.
    pub everything: bool,
    /// Pictures too: their text, read by Windows' OCR (ocr.rs).
    pub ocr: bool,
}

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
pub fn pattern(search: &DocSearch) -> Result<Regex, regex::Error> {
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

/// Bumped by each Documents search and Stop: an older search's workers stop. One serves the process because a
/// window runs one Documents search at a time.
static RUN: AtomicU64 = AtomicU64::new(0);

/// Starts a Documents search: the one before stops.
pub fn begin() -> u64 {
    RUN.fetch_add(1, Ordering::SeqCst) + 1
}

/// Stops the Documents search running, if any.
pub fn cancel() {
    RUN.fetch_add(1, Ordering::SeqCst);
}

pub(super) fn current(run: u64) -> bool {
    RUN.load(Ordering::SeqCst) == run
}

/// Stops `run`, unless a newer search already did.
fn stop(run: u64) {
    let _ = RUN.compare_exchange(run, run + 1, Ordering::SeqCst, Ordering::SeqCst);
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
/// `found` as it's read, until there are no more or `run` stops; how many couldn't be read.
fn read_all(queue: mpsc::Receiver<PathBuf>, run: u64, found: &mpsc::SyncSender<Document>) -> usize {
    let queue = Mutex::new(queue);
    let failed = AtomicUsize::new(0);
    let workers = readers();
    let next = || loop {
        let received = queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(Duration::from_millis(100));
        match received {
            Ok(path) => return Some(path),
            Err(RecvTimeoutError::Timeout) if current(run) => {}
            Err(_) => return None,
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let (found, next, failed) = (found.clone(), &next, &failed);
            scope.spawn(move || {
                let mut reader: Option<Reader> = None;
                while let Some(path) = next() {
                    if !current(run) {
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
                        failed.fetch_add(1, Ordering::Relaxed);
                        break;
                    };
                    match r.read(&path, run) {
                        Ok(lines) => {
                            let lines = Arc::new(lines);
                            if let Some(key) = key {
                                remember(key, lines.clone());
                            }
                            let _ = found.send(Document { path, lines });
                        }
                        Err(why) => {
                            if current(run) {
                                failed.fetch_add(1, Ordering::Relaxed);
                            }
                            // The worker is gone, or stuck on it: a new one for the next file.
                            if matches!(why, WorkerError::Ended) {
                                reader = None;
                            }
                        }
                    }
                }
            });
        }
    });
    failed.into_inner()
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
pub(super) fn text_match(
    path: &Path,
    line: usize,
    label: &str,
    text: &str,
    spans: &[(usize, usize)],
) -> crate::TextMatch {
    crate::TextMatch {
        // A match is the window's, which holds its path as text.
        path: into_text(path),
        text: Some(format!("{text}\n")),
        line_number: Some(line as u64),
        hits: spans.to_vec(),
        first: spans.first().map(|&(start, end)| start..end),
        label: (!label.is_empty()).then(|| label.to_string()),
    }
}

/// Runs Documents search `run` (from `begin`): finds the documents under `roots`, reads them, and sends what
/// matches (`send`, in batches), then how long it took; until all are read, `max` matches came, or another search
/// started.
pub fn search(
    run: u64,
    roots: &[String],
    request: &DocSearch,
    pattern: &Regex,
    max: usize,
    send: impl Fn(crate::TextSaid),
) {
    use crate::TextSaid;
    let started = Instant::now();
    let (paths, queue) = mpsc::sync_channel(256);
    let (found, documents) = documents_channel();
    let mut batch = Vec::new();
    let mut matches = 0usize;
    std::thread::scope(|scope| {
        scope.spawn(move || walk(roots, request, run, &paths));
        let readers = scope.spawn(move || read_all(queue, run, &found));
        let mut last_sent = Instant::now();
        for document in documents {
            if !current(run) {
                break;
            }
            for (line, label, text) in counted_by_place(&document.lines) {
                let spans: Vec<_> = pattern.find_iter(text).map(|m| (m.start(), m.end())).collect();
                if !spans.is_empty() {
                    batch.push(text_match(&document.path, line, label, text, &spans));
                    matches += 1;
                    if matches >= max {
                        break;
                    }
                }
            }
            if !batch.is_empty() && (batch.len() >= 1000 || last_sent.elapsed() >= Duration::from_millis(50)) {
                send(TextSaid::Matches(std::mem::take(&mut batch)));
                last_sent = Instant::now();
            }
            if matches >= max {
                stop(run);
                break;
            }
        }
        let _ = readers.join();
    });
    if !batch.is_empty() {
        send(TextSaid::Matches(batch));
    }
    send(TextSaid::Summary {
        elapsed_ms: Some(started.elapsed().as_secs_f64() * 1000.),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // `begin` counts for the whole process, so no other test may start a search meanwhile.
        let _search = super::super::SEARCH_TEST.lock().unwrap_or_else(PoisonError::into_inner);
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
                read_all(queue, begin(), &found);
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
