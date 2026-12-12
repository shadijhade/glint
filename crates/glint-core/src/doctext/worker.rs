//! The worker processes that read documents. Each is Glint started with --doc-worker, which reads a question a line
//! on its standard input (a line of JSON: a document's path, and the language to say why it can't be read in) and
//! answers each with a line of JSON.

use super::search::current;
use super::{Lines, read};
use crate::said;
use glint_model::english;
use glint_model::i18n::{self, Language, speaking};
use glint_model::paths::into_text;
use glint_win::job_objects::Job;
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const WORKER_ARG: &str = "--doc-worker";
const FILE_TIMEOUT: Duration = Duration::from_secs(30);
const MEMORY: usize = 1 << 30;

/// What a worker is asked: a document, and the language to say why it can't be read in.
#[derive(Serialize, Deserialize)]
struct Ask {
    /// The document's path as text: what a worker that doesn't read `path_wide` uses, with U+FFFD for an
    /// unpaired surrogate.
    path: String,
    /// The path's UTF-16 units, which a name with an unpaired surrogate needs: a `String` can't hold it.
    /// Read in place of `path` when it's there, so an older worker still reads the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path_wide: Option<Vec<u16>>,
    /// The interface's language, by its code ("de"). The worker is a process of its own, which speaks English
    /// unless it's told otherwise.
    language: String,
}

impl Ask {
    /// The question about `path`, in the interface's language now.
    fn new(path: &Path) -> Self {
        Ask {
            path: into_text(path),
            path_wide: Some(path.as_os_str().encode_wide().collect()),
            language: i18n::current().code().to_string(),
        }
    }

    /// The document's path: its UTF-16 units when the ask has them, else its text.
    fn path(&self) -> PathBuf {
        match &self.path_wide {
            Some(units) => PathBuf::from(OsString::from_wide(units)),
            None => PathBuf::from(&self.path),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Answer {
    #[serde(default)]
    lines: Lines,
    #[serde(default)]
    error: Option<String>,
}

/// Glint started as a document reader: answers each question on its standard input (a line of JSON) with the
/// document's lines, until its input ends; before anything of the app starts (main.rs).
pub fn worker() -> Option<i32> {
    if std::env::args_os().nth(1).as_deref() != Some(OsStr::new(WORKER_ARG)) {
        return None;
    }
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let answer = answer(&line);
        let mut json = serde_json::to_vec(&answer).unwrap_or_else(|_| b"{}".to_vec());
        json.push(b'\n');
        if out.write_all(&json).and_then(|()| out.flush()).is_err() {
            break;
        }
    }
    Some(0)
}

/// The answer to the question `line`: the document's lines, or why not in the language the question names.
fn answer(line: &str) -> Answer {
    let read = serde_json::from_str::<Ask>(line)
        .map_err(|e| e.to_string())
        .and_then(|ask| {
            let language = Language::from_code(&ask.language).unwrap_or(Language::En);
            read(&ask.path()).map_err(|e| speaking(language, || e.to_string()))
        });
    match read {
        Ok(lines) => Answer { lines, error: None },
        Err(error) => Answer {
            lines: Vec::new(),
            error: Some(error),
        },
    }
}

/// Why a worker process gave no lines for a document.
#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    /// The worker process couldn't be started.
    #[error(transparent)]
    Start(io::Error),
    /// The worker couldn't read the document. It sends its [`Error`](super::Error) as text.
    #[error("{0}")]
    Unread(String),
    /// The worker ended, took too long, or its search stopped.
    #[error("{}", said(english!("The document reader couldn't read it"), &[]))]
    Ended,
}

/// A document's lines, read by a worker process of its own (kept for the next one, not shared with a read under
/// way), as Documents search reads them: the way to read a document without risking the app on a hostile one (the
/// PDF preview's too).
///
/// # Errors
///
/// When the worker can't be started ([`WorkerError::Start`]), ends before answering ([`WorkerError::Ended`]), or
/// can't read the document ([`WorkerError::Unread`]).
pub fn read_isolated(path: &Path) -> Result<Lines, WorkerError> {
    // One worker kept between calls, so that every read after the first skips starting a process. A read
    // that finds it busy starts one of its own, so a long one doesn't delay another view's.
    static READERS: Kept<Reader> = Kept::new();
    let mut reader = READERS.take(Reader::start).map_err(WorkerError::Start)?;
    for _ in 0..2 {
        match reader.read(path, None) {
            // It died on that one, or took too long: a new one for the next.
            Err(WorkerError::Ended) => reader = Reader::start().map_err(WorkerError::Start)?,
            read => {
                READERS.keep(reader);
                return read;
            }
        }
    }
    Err(WorkerError::Ended)
}

/// At most one item kept between calls. A caller takes it, or starts its own rather than wait for it.
struct Kept<T>(Mutex<Option<T>>);

impl<T> Kept<T> {
    const fn new() -> Self {
        Kept(Mutex::new(None))
    }

    /// The kept item, or one `start` makes when none is kept.
    ///
    /// # Errors
    ///
    /// When nothing is kept and `start` fails.
    fn take(&self, start: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        if let Some(item) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            return Ok(item);
        }
        start()
    }

    /// Keeps `item` for the next caller, unless another was kept meanwhile: one is enough.
    fn keep(&self, item: T) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.is_none() {
            *kept = Some(item);
        }
    }
}

/// A worker process and its pipes; dropping it (its job) ends it.
pub(super) struct Reader {
    _job: Job,
    child: Child,
    stdin: ChildStdin,
    answers: mpsc::Receiver<String>,
}

impl Reader {
    /// Starts a worker process for reading documents.
    ///
    /// # Errors
    ///
    /// When this program can't be found or started, or the worker can't be talked to.
    pub(super) fn start() -> io::Result<Self> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        let mut child = Command::new(std::env::current_exe()?)
            .arg(WORKER_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
            .spawn()?;
        // In its job before it's given a document (it reads nothing until then).
        let job = match Job::limited(MEMORY).and_then(|job| job.assign(&child).map(|()| job)) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(io::Error::other(windows::core::Error::from(e)));
            }
        };
        let (Some(stdout), Some(stdin)) = (child.stdout.take(), child.stdin.take()) else {
            let _ = child.kill();
            return Err(io::Error::other("Couldn't talk to the document reader."));
        };
        let (tx, answers) = mpsc::channel();
        crate::named_thread("doc-reader", move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Reader {
            _job: job,
            child,
            stdin,
            answers,
        })
    }

    /// A document's lines, or why not; `Ended` when the worker died on it, took too long or `run`
    /// stopped (then it's ended, and a new one reads the next).
    ///
    /// # Errors
    ///
    /// [`WorkerError::Ended`] when the worker died, took too long or `run` stopped; [`WorkerError::Unread`] when it
    /// can't read the document.
    pub(super) fn read(&mut self, path: &Path, run: Option<u64>) -> Result<Lines, WorkerError> {
        // The worker reads a question per line of JSON.
        let mut line = serde_json::to_vec(&Ask::new(path)).map_err(|_| WorkerError::Ended)?;
        line.push(b'\n');
        self.stdin
            .write_all(&line)
            .and_then(|()| self.stdin.flush())
            .map_err(|_| WorkerError::Ended)?;
        let started = Instant::now();
        loop {
            match self.answers.recv_timeout(Duration::from_millis(100)) {
                // Only the worker's answers are lines of JSON.
                Ok(answer) => {
                    let Ok(answer) = serde_json::from_str::<Answer>(&answer) else {
                        continue;
                    };
                    return match answer.error {
                        Some(e) => Err(WorkerError::Unread(e)),
                        None => Ok(answer.lines),
                    };
                }
                Err(RecvTimeoutError::Timeout) if started.elapsed() < FILE_TIMEOUT && run.is_none_or(current) => {}
                Err(_) => return Err(WorkerError::Ended),
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kept worker is reused; one that is taken is replaced rather than waited for; and only one is kept.
    #[test]
    fn a_kept_item_is_reused_and_a_taken_one_is_started_again() {
        let pool: Kept<u32> = Kept::new();
        let starts = std::cell::Cell::new(0);
        let start = || {
            starts.set(starts.get() + 1);
            Ok(7)
        };
        assert_eq!(pool.take(start).unwrap(), 7, "nothing kept: started");
        assert_eq!(starts.get(), 1);
        pool.keep(9);
        assert_eq!(pool.take(start).unwrap(), 9, "the kept one is reused");
        assert_eq!(starts.get(), 1);
        // The kept one is out (a read under way): another caller starts its own instead of waiting.
        assert_eq!(pool.take(start).unwrap(), 7);
        assert_eq!(starts.get(), 2);
        // Two kept at once is one too many: the second is dropped.
        pool.keep(1);
        pool.keep(2);
        assert_eq!(pool.take(start).unwrap(), 1);
        // A start that fails is passed on.
        assert!(Kept::<u32>::new().take(|| Err(io::Error::other("no worker"))).is_err());
    }

    /// The worker is a process of its own: it says why a document can't be read in the language it is asked in,
    /// which is the interface's when the question is made.
    #[test]
    fn the_worker_says_why_in_the_language_it_is_asked_in() {
        let dir = std::env::temp_dir().join(format!("glint-doc-language-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.pdf");
        // Bigger than a document is read: its size is all that's looked at.
        std::fs::File::create(&big)
            .and_then(|file| file.set_len(super::super::MAX_FILE + 1))
            .unwrap();
        let ask = speaking(Language::Pseudo, || Ask::new(&big));
        assert_eq!(ask.language, "qps-ploc");
        let answer = answer(&serde_json::to_string(&ask).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        let why = answer.error.expect("too big to read");
        assert!(why.starts_with('[') && why.ends_with(']'), "{why}");
    }

    /// A document whose name has an unpaired surrogate is asked for as it is: the ask's text can't hold it,
    /// its UTF-16 units can.
    #[test]
    fn a_document_named_with_an_unpaired_surrogate_is_asked_for_as_it_is() {
        let dir = std::env::temp_dir().join(format!("glint-doc-surrogate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::testing::name_with("a", 0xD800, ".txt"));
        std::fs::write(&path, "kept").unwrap();
        let question = serde_json::to_string(&Ask::new(&path)).unwrap();
        let answer = answer(&question);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(answer.error, None);
        assert_eq!(answer.lines, vec![("line 1".to_string(), "kept".to_string())]);
    }
}
