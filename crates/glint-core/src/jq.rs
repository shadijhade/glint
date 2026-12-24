//! JSON, YAML and TOML files as a tree, and jq filters over them.
//!
//! The file is read in a worker: Glint itself, started with `--data-worker`, reading it with jaq's
//! readers (jaq-json, jaq-fmts) and writing each document as a line of JSON. A filter runs in jaq, the jq
//! clone in Rust, an optional tool installed on demand (it would add 4 MB to Glint compiled in), fed the
//! file through its standard input. A file can be anything and a filter is typed by hand, so neither may
//! take the app down (a stack overflow aborts the process it happens in, and `[range(1e9)]` eats memory):
//! both run in a job object that holds them to 1 GB of memory and no child processes and dies with Glint,
//! they're stopped after 10 seconds, and a newer query (or Stop) stops the one before.

use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::fsx::{Unreported, unreported};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use glint_model::english;
use glint_model::format::plural;
use glint_model::i18n;
use glint_model::num::usize_from_u64;
use glint_model::paths::into_text;
use glint_win::job_objects::Job;

const WORKER_ARG: &str = "--data-worker";
/// The biggest file read (the preview offers the tree up to this size).
const MAX_INPUT: u64 = 64 << 20;
/// The most values kept, and the most JSON: past either, the rest is cut.
const MAX_VALUES: usize = 100_000;
const MAX_OUTPUT: usize = 64 << 20;
const DEADLINE: Duration = Duration::from_secs(10);
const MEMORY: usize = 1 << 30;

/// `time` as a count of whole seconds in the interface's language, in the form the language has for that count.
fn seconds(time: Duration) -> String {
    plural(usize_from_u64(time.as_secs()), "second")
}

/// Why a file or a filter over it gave no values, said in the interface's language with jaq's words in it as jaq
/// gives them. The worker writes its error's text to its standard error, in the language it was asked in.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Stop, or a newer query, which the window says in its own words.
    #[error("{}", crate::cancel::CANCELLED)]
    Stopped,
    /// The format isn't one of "json", "yaml" or "toml".
    #[error("{}", said(english!("“{format}” isn't a format Glint shows a tree for."), &[("format", .0.as_str())]))]
    UnknownFormat(String),
    /// The file is over the size limit.
    #[error(
        "{}",
        said(english!("This file is over {size} MB, too big for the tree."), &[("size", &(MAX_INPUT >> 20).to_string())])
    )]
    TooBig,
    /// The file isn't UTF-8 text.
    #[error("{}", said(english!("This file isn't valid UTF-8 text."), &[]))]
    NotUtf8,
    /// The file isn't UTF-16 text.
    #[error("{}", said(english!("This file isn't valid UTF-16 text."), &[]))]
    NotUtf16,
    /// The error is jaq's, which has a type for each format.
    #[error(
        "{}",
        said(
            english!("This file can't be read as {format}: {error}"),
            &[("format", .format.as_str()), ("error", &on_line(*.line, .error))]
        )
    )]
    Unreadable {
        /// The format the file was read as.
        format: String,
        /// The line it is about, where the message doesn't name it.
        line: Option<usize>,
        /// The reader's message.
        error: String,
    },
    /// A JSON file with a comment in it, in this line, as the settings of many programs have them.
    #[error(
        "{}",
        said(
            english!("This file has a comment in line {n}, which JSON doesn't allow."),
            &[("n", &.0.to_string())]
        )
    )]
    Commented(usize),
    /// Reading the file went over the memory limit.
    #[error(
        "{}",
        said(english!("This file needs more memory than a preview has (1 GB), or is nested too deep."), &[])
    )]
    FileMemory,
    /// The filter went over the memory limit.
    #[error(
        "{}",
        said(english!("The filter needed more memory than a preview has (1 GB), or went too deep."), &[])
    )]
    FilterMemory,
    /// The filter ran out of time.
    #[error(
        "{}",
        said(english!("The filter was stopped after {time}."), &[("time", &seconds(DEADLINE))])
    )]
    TooSlow,
    /// The `jaq` tool can't be run.
    #[error(transparent)]
    Jaq(#[from] crate::tools::Error),
    /// The Windows job that limits the worker couldn't be set up.
    #[error(transparent)]
    Job(#[from] windows::core::Error),
    /// Text that should be JSON isn't, such as the request to the worker.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// The file couldn't be read.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The process that reads the file or runs the filter couldn't be started or waited for: Windows' own words.
    #[error(transparent)]
    Process(io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl Error {
    /// The line of the file that is wrong, where that is known. A comment isn't, for the program that the file is of.
    fn line(&self) -> Option<usize> {
        match self {
            Error::Unreadable { line, .. } => *line,
            _ => None,
        }
    }
}

/// What the worker says of a file that it can't read: why, and under it the number of the line that is about.
fn told(why: &Error) -> String {
    let words: String = why.to_string().chars().take(4000).collect();
    match why.line() {
        Some(line) => format!("{words}\n{line}"),
        None => words,
    }
}

/// What [`told`] put together.
fn heard(message: &str) -> (&str, Option<usize>) {
    let apart = message.rsplit_once('\n');
    apart
        .and_then(|(words, line)| Some((words, Some(line.parse().ok()?))))
        .unwrap_or((message, None))
}

/// A reader's message, after the line that it is about.
fn on_line(line: Option<usize>, error: &str) -> String {
    match line {
        // For translators: in "This file can't be read as JSON: {error}", where the reader stopped and its own words, which
        // are English: "line 2: value expected".
        Some(n) => said(
            english!("line {n}: {error}"),
            &[("n", &n.to_string()), ("error", error)],
        ),
        None => error.to_owned(),
    }
}

/// What the worker is asked: a file, its format, and the language to say why it can't be read in.
#[derive(Serialize, Deserialize)]
struct Ask {
    /// The file's path as text: what a worker that doesn't read `path_wide` uses, with U+FFFD for an unpaired
    /// surrogate.
    path: String,
    /// The path's UTF-16 units, which a name with an unpaired surrogate needs: a `String` can't hold it.
    /// Read in place of `path` when it's there, so an older worker still reads the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path_wide: Option<Vec<u16>>,
    /// "json", "yaml" or "toml".
    format: String,
    /// The interface's language, by its code ("de"). The worker is a process of its own, which speaks English
    /// unless it's told otherwise.
    language: String,
}

impl Ask {
    /// The worker's question about `path` read as `format`, in the interface's language now.
    fn new(path: PathBuf, format: String) -> Self {
        let path_wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        Ask {
            path: into_text(path),
            path_wide: Some(path_wide),
            format,
            language: i18n::current().code().to_string(),
        }
    }

    /// The file's path: its UTF-16 units when the ask has them, else its text.
    fn path(&self) -> PathBuf {
        match &self.path_wide {
            Some(units) => PathBuf::from(OsString::from_wide(units)),
            None => PathBuf::from(&self.path),
        }
    }
}

/// What a query answered: how it ended, and its values as the worker printed them (a JSON array, read where
/// they're shown).
#[derive(Debug)]
pub struct Queried {
    /// The values stopped at the caps.
    pub truncated: bool,
    /// The file couldn't be read as its format, the filter didn't compile, or it stopped with an
    /// error (after the values before it).
    pub error: Option<String>,
    /// The line of the file that the error is about, where that is known.
    pub line: Option<usize>,
    /// How long the query took, in milliseconds.
    pub elapsed: f64,
    /// The values as a JSON array, in UTF-8.
    pub values: Vec<u8>,
}

/// Glint started as the data worker: reads the one file asked on its standard input, writes its
/// documents as lines of JSON and exits, before anything of the app starts (main.rs). Its exit code, or `None`
/// when this isn't the worker.
#[must_use]
pub fn worker() -> Option<i32> {
    if std::env::args_os().nth(1).as_deref() != Some(OsStr::new(WORKER_ARG)) {
        return None;
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    let answered = answer(&mut io::stdin().lock(), &mut out);
    unreported(out.flush(), Unreported::NowhereToReport);
    Some(match answered {
        Ok(()) => 0,
        Err(why) => {
            eprint!("{why}");
            2
        }
    })
}

/// The worker's answer to the question on `input`: the file's documents, written to `out`.
///
/// # Errors
///
/// Why the file couldn't be read, as [`told`] in the language the question names (English when the question can't be
/// read).
fn answer(input: &mut impl BufRead, out: &mut impl Write) -> Result<(), String> {
    let mut line = String::new();
    let ask = input
        .read_line(&mut line)
        .map_err(Error::Io)
        .and_then(|_| serde_json::from_str::<Ask>(&line).map_err(Error::Json));
    let language = ask
        .as_ref()
        .ok()
        .and_then(|ask| i18n::Language::from_code(&ask.language))
        .unwrap_or(i18n::Language::En);
    ask.and_then(|ask| read_values(&ask, out))
        .map_err(|e| i18n::speaking(language, || told(&e)))
}

/// A file's text: UTF-8 without its byte order mark, or UTF-16 by its mark.
///
/// # Errors
///
/// When the bytes aren't valid UTF-8 or, with a UTF-16 mark, UTF-16.
fn decode(bytes: Vec<u8>) -> Result<String, Error> {
    let utf16 = |bytes: &[u8], le: bool| {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| {
                if le {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            })
            .collect();
        String::from_utf16(&units).map_err(|_| Error::NotUtf16)
    };
    match bytes.as_slice() {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|_| Error::NotUtf8),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        _ => String::from_utf8(bytes).map_err(|_| Error::NotUtf8),
    }
}

/// A file's text, up to the size limit.
///
/// # Errors
///
/// When `path` can't be opened or read, or is over the size limit ([`Error::TooBig`]).
fn read_text(path: &Path) -> Result<String, Error> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_INPUT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(Error::TooBig);
    }
    decode(bytes)
}

/// Reads the file as its format and writes each document in it as a line of JSON to `out`; the
/// documents before one that can't be read are written.
///
/// # Errors
///
/// When the file can't be read as its format ([`Error::Unreadable`]) or `out` can't be written to.
fn read_values(ask: &Ask, out: &mut impl Write) -> Result<(), Error> {
    use jaq_fmts::read::yaml::{self, Error as Unread};
    use jaq_json::Val;
    let text = read_text(&ask.path())?;
    let pp = jaq_json::write::Pp::default();
    let unreadable = |line: Option<usize>, error: &str| Error::Unreadable {
        format: ask.format.to_uppercase(),
        line,
        error: error.to_owned(),
    };
    // The preview breaks a text into lines the same way. What is missing at the end is missing behind the last thing
    // written, not in the empty line under it.
    let (end, written) = (if text.contains('\n') { b'\n' } else { b'\r' }, text.trim_ascii_end());
    let line_at = |at| written.bytes().take(at).filter(|byte| *byte == end).count() + 1;
    // The reader of JSON counts the bytes, as "byte offset 4: value expected".
    let not_json = |e: String| {
        let place = e.strip_prefix("byte offset ").and_then(|rest| rest.split_once(": "));
        let place = place.and_then(|(at, what)| Some((at.parse::<usize>().ok()?, what)));
        // In a string such letters are no comment.
        if let Some((at, what)) = place
            && what.ends_with(" expected")
            && text
                .get(at..)
                .is_some_and(|rest| rest.starts_with("//") || rest.starts_with("/*"))
        {
            return Error::Commented(line_at(at));
        }
        // It has read what a string can't hold, which may be the end of the line.
        let line = place.map(|(at, what)| line_at(at.saturating_sub(usize::from(what.starts_with("invalid ")))));
        unreadable(line, place.map_or(&e, |(_, what)| what))
    };
    let not_yaml = |e: Unread| match &e {
        // At the end of a text the reader is on the line after its last.
        Unread::Lex(e) => unreadable(Some(e.marker().line().min(line_at(text.len()))), e.info()),
        Unread::Scalar(..) => unreadable(None, &e.to_string()),
    };
    let mut write = |value: Val| -> Result<(), Error> {
        jaq_json::write::write(out, &pp, 0, &value)?;
        Ok(out.write_all(b"\n")?)
    };
    match ask.format.as_str() {
        "json" => jaq_json::read::parse_many(text.as_bytes())
            .try_for_each(|value| write(value.map_err(|e| not_json(e.to_string()))?)),
        "yaml" => yaml::parse_many(&text).try_for_each(|value| write(value.map_err(not_yaml)?)),
        "toml" => {
            let value = jaq_fmts::read::toml::parse(&text);
            write(value.map_err(|e| unreadable(Some(line_at(e.span.start)), &e.to_string()))?)
        }
        other => Err(Error::UnknownFormat(other.to_string())),
    }
}

/// A line of jaq's JSON as JSON: it writes NaN and ±Infinity bare, which JSON has no words for, so
/// those (outside strings) become null.
fn json_safe(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains("NaN") && !line.contains("Infinity") {
        return line.into();
    }
    let mut out = String::with_capacity(line.len());
    let (mut in_string, mut escaped) = (false, false);
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        if in_string {
            in_string = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else if c == '"' {
            in_string = true;
        } else if let Some(after) = ["-Infinity", "Infinity", "NaN"]
            .iter()
            .find_map(|w| rest.strip_prefix(w))
        {
            out.push_str("null");
            rest = after;
            continue;
        }
        out.push(c);
        rest = rest.strip_prefix(c).unwrap_or_default();
    }
    out.into()
}

/// Where a view runs its queries, one at a time. A newer query ends the one before it, and [`Slot::stop`] ends the
/// one running. The preview pane and Quick Look each have their own, so a query in one never ends the other's.
#[derive(Clone, Default)]
pub struct Slot(Arc<Mutex<Running>>);

/// A slot's query under way, if any.
#[derive(Default)]
struct Running {
    /// Numbers the slot's queries, so that a query can tell whether the job held is still its own.
    queries: u64,
    /// The query under way, by its number, and the job whose closing ends its run.
    job: Option<(u64, Job)>,
}

impl Slot {
    /// Ends the query under way in this slot, if any, which then answers [`Error::Stopped`].
    pub fn stop(&self) {
        self.lock().job.take();
    }

    /// Holds `job` as the slot's query, which ends the one before it: the query's number.
    fn hold(&self, job: Job) -> u64 {
        let mut running = self.lock();
        running.queries += 1;
        let me = running.queries;
        running.job = Some((me, job));
        me
    }

    /// Closes query `me`'s job, which ends its run if it is still going. Whether `me` was still the slot's query,
    /// not ended by a newer one or a stop.
    fn release(&self, me: u64) -> bool {
        let mut running = self.lock();
        let still = running.job.as_ref().is_some_and(|(id, _)| *id == me);
        if still {
            running.job = None;
        }
        still
    }

    fn lock(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a run printed: its values, one per line (made JSON), up to the caps.
struct Printed {
    values: Vec<u8>,
    count: usize,
    truncated: bool,
}

/// Reads the values a run prints, a line each, into a JSON array; past the caps it stops reading (the
/// run is ended then, with its job).
fn values_of(pipe: impl Read + Send + 'static) -> mpsc::Receiver<Printed> {
    let (tx, rx) = mpsc::channel();
    crate::named_thread("jq-values", move || {
        let mut printed = Printed {
            values: b"[".to_vec(),
            count: 0,
            truncated: false,
        };
        for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if printed.count == MAX_VALUES || printed.values.len() + line.len() > MAX_OUTPUT {
                printed.truncated = true;
                break;
            }
            if printed.count > 0 {
                printed.values.push(b',');
            }
            printed.values.extend_from_slice(json_safe(line).as_bytes());
            printed.count += 1;
        }
        printed.values.push(b']');
        let _ = tx.send(printed);
    });
    rx
}

/// Reads all of a pipe on a thread, up to `cap` bytes (past that, the rest is drained unread).
fn text_of(mut pipe: impl Read + Send + 'static, cap: usize) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    crate::named_thread("jq-text", move || {
        let mut kept = Vec::new();
        unreported(
            (&mut pipe).take(cap as u64).read_to_end(&mut kept),
            Unreported::ChildMessages,
        );
        unreported(io::copy(&mut pipe, &mut io::sink()), Unreported::ChildMessages);
        let _ = tx.send(String::from_utf8_lossy(&kept).trim().to_string());
    });
    rx
}

/// Runs `filter` over the documents of the file in a worker process held in `slot`, until it ends, is stopped or runs
/// too long.
///
/// # Errors
///
/// When `format` isn't a known one, the file is too big or can't be read, the worker or jaq can't be started, the
/// filter fails, or the query is stopped or too slow.
///
/// # Panics
///
/// If the spawned worker has no stdout, stderr or stdin pipe, which its command asks for.
fn query(path: PathBuf, format: String, filter: &str, slot: &Slot) -> Result<Queried, Error> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    let started = Instant::now();
    if !matches!(format.as_str(), "json" | "yaml" | "toml") {
        return Err(Error::UnknownFormat(format));
    }
    // Opened here, so a file that can't be read is this query's error rather than an empty input, or words of the
    // worker's.
    let file = std::fs::File::open(&path)?;
    if file.metadata()?.len() > MAX_INPUT {
        return Err(Error::TooBig);
    }
    // The file as it is: Glint's worker reads it. A filter: jaq runs it over the file, given on its
    // standard input, so neither starts on anything before it's in its job.
    let filter = filter.trim();
    let as_is = filter.is_empty() || filter == ".";
    let input = (!as_is).then_some(file);
    // Asked here, so it's in the language of the thread that asks.
    let ask = Ask::new(path, format.clone());
    let mut child = answerer(as_is, &ask.format, filter)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .spawn()
        .map_err(Error::Process)?;
    let job = match Job::limited(MEMORY).and_then(|job| job.assign(&child).map(|()| job)) {
        Ok(job) => job,
        Err(e) => {
            let _ = child.kill();
            return Err(windows::core::Error::from(e).into());
        }
    };
    // The slot's query before this one, if any, ends here.
    let me = slot.hold(job);
    // The three were asked for as pipes just above, so each is there to take.
    let values = values_of(child.stdout.take().expect("stdout is a pipe"));
    let message = text_of(child.stderr.take().expect("stderr is a pipe"), 16 << 10);
    let mut stdin = child.stdin.take().expect("stdin is a pipe");
    crate::named_thread("jq-stdin", move || {
        // Either way the pipe closes after, so the run sees the end of its input. Input cut short fails the run,
        // which reports it.
        let written = match input {
            None => serde_json::to_vec(&ask).map_err(io::Error::other).and_then(|mut line| {
                line.push(b'\n');
                stdin.write_all(&line)
            }),
            Some(file) => io::copy(&mut file.take(MAX_INPUT), &mut stdin).map(|_| ()),
        };
        unreported(written, Unreported::NextStepReports);
    });
    let printed = values.recv_timeout(DEADLINE.saturating_sub(started.elapsed()));
    // Done, cut or out of time, the query's job closes now, which ends the run if it's still going.
    let stopped = !slot.release(me);
    let status = child.wait().map_err(Error::Process)?;
    let message = message.recv().unwrap_or_default();
    if stopped {
        return Err(Error::Stopped);
    }
    let Ok(printed) = printed else {
        return Err(Error::TooSlow);
    };
    let (words, line) = if as_is {
        heard(&message)
    } else {
        (message.as_str(), None)
    };
    let error = match status.code() {
        _ if printed.truncated => None,
        Some(0) => None,
        // An exit code of its own, with why on its standard error ("Error: cannot index…").
        Some(code) if (1..256).contains(&code) => Some(words.strip_prefix("Error: ").unwrap_or(words).to_string()),
        // Ended by its job (out of memory), or a stack overflow.
        _ if as_is => return Err(Error::FileMemory),
        _ => return Err(Error::FilterMemory),
    };
    Ok(Queried {
        truncated: printed.truncated,
        error,
        line,
        elapsed: started.elapsed().as_secs_f64() * 1000.0,
        values: printed.values,
    })
}

/// The process that answers a query: Glint's worker for the file as it is, jaq for a filter.
///
/// # Errors
///
/// When this exe's path can't be read, or jaq isn't installed.
fn answerer(as_is: bool, format: &str, filter: &str) -> Result<Command, Error> {
    if as_is {
        let mut worker = Command::new(std::env::current_exe().map_err(Error::Process)?);
        worker.arg(WORKER_ARG);
        return Ok(worker);
    }
    let mut jaq = crate::tools::command("jaq")?;
    jaq.args([
        "--from",
        format,
        "--compact-output",
        "--monochrome-output",
        "--",
        filter,
    ]);
    Ok(jaq)
}

/// A JSON, YAML or TOML file's documents through a jq filter ("." for the file as it is), run in `slot`, where it ends
/// the query before it and [`Slot::stop`] ends it.
///
/// # Errors
///
/// Any error from `query`, or from the task that runs it.
pub async fn jq_query(path: PathBuf, format: String, filter: String, slot: Slot) -> Result<Queried, Error> {
    spawn_blocking(move || query(path, format, &filter, &slot)).await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Reads `text` as `format` in a worker: what it wrote.
    ///
    /// # Errors
    ///
    /// When the worker ends with an error; what it wrote before comes with the message.
    fn read(text: &[u8], format: &str) -> Result<String, (String, String)> {
        /// Numbers the documents, so that tests running at once write their own.
        static DOCS: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "glint-jq-{}-{}",
            std::process::id(),
            DOCS.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc");
        std::fs::write(&path, text).unwrap();
        let mut out = Vec::new();
        let read = read_values(&Ask::new(path, format.into()), &mut out);
        let _ = std::fs::remove_dir_all(&dir);
        let out = String::from_utf8(out).unwrap();
        read.map(|()| out.clone()).map_err(|e| (out, e.to_string()))
    }

    #[test]
    fn reads_json_yaml_and_toml_as_lines_of_json() {
        assert_eq!(
            read(
                b"{\"a\": [1, 2, {\"b\": null}], \"big\": 123456789012345678901234567890}",
                "json"
            )
            .unwrap(),
            "{\"a\":[1,2,{\"b\":null}],\"big\":123456789012345678901234567890}\n"
        );
        assert_eq!(read(b"\xEF\xBB\xBF{\"a\": 1} [2]", "json").unwrap(), "{\"a\":1}\n[2]\n");
        assert_eq!(
            read(
                b"name: glint\ntools: [fd, rg]\nbase: &b {x: 1}\nuse: *b\n---\nname: second\n",
                "yaml"
            )
            .unwrap(),
            "{\"name\":\"glint\",\"tools\":[\"fd\",\"rg\"],\"base\":{\"x\":1},\"use\":{\"x\":1}}\n{\"name\":\"second\"}\n"
        );
        assert_eq!(
            read(b"[package]\nname = \"glint\"\nversion = \"0.6.0\"\n", "toml").unwrap(),
            "{\"package\":{\"name\":\"glint\",\"version\":\"0.6.0\"}}\n"
        );
        // UTF-16, as some Windows tools write JSON.
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("[\"é\"]".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(read(&utf16, "json").unwrap(), "[\"é\"]\n");
    }

    #[test]
    fn says_why_a_file_cant_be_read() {
        let (out, e) = read(b"[1] {", "json").unwrap_err();
        assert_eq!(out, "[1]\n", "the documents before stay");
        assert!(e.starts_with("This file can't be read as JSON"), "{e}");
        let (_, e) = read("{\n  \"é\": 1,\n  window\n}".as_bytes(), "json").unwrap_err();
        assert_eq!(e, "This file can't be read as JSON: line 3: value expected");
        // As many settings files are written: with a comment in them, before a value or behind one.
        for text in [
            "{\n  \"é\": 1,\n  // The window\n}",
            "{\n  \"é\": 1,\n  /* The window */ \"b\": 2\n}",
            "{\n  \"é\":\n  1 // The window\n}",
        ] {
            let (_, e) = read(text.as_bytes(), "json").unwrap_err();
            assert_eq!(e, "This file has a comment in line 3, which JSON doesn't allow.");
        }
        let (_, e) = read(br#"{"a": "\q//"}"#, "json").unwrap_err();
        assert_eq!(e, "This file can't be read as JSON: line 1: invalid escape character q");
        // A string without its last quotation mark, with either end of a line.
        for text in [
            "{\n  \"a\": \"b,\n  \"c\": 1\n}",
            "{\r\n  \"a\": \"b,\r\n  \"c\": 1\r\n}",
        ] {
            let (_, e) = read(text.as_bytes(), "json").unwrap_err();
            assert_eq!(
                e,
                "This file can't be read as JSON: line 2: invalid string control character"
            );
        }
        let (_, e) = read(b"window:\n  width: 1280\n start: [a, b]\n", "yaml").unwrap_err();
        assert!(e.starts_with("This file can't be read as YAML: line 3: "), "{e}");
        assert!(!e.contains("byte"), "{e}");
        let (_, e) = read(b"a: [1, 2", "yaml").unwrap_err();
        assert!(e.starts_with("This file can't be read as YAML: line 1: "), "{e}");
        assert!(read(b"a: !!int b", "yaml").unwrap_err().1.contains("YAML: scalar"));
        // What is missing at the end belongs to the last line with something in it.
        for (text, format, line) in [
            ("{\n  \"a\": 1,\n  \"b\": 2\n", "json", 3),
            ("x: 1\na: [1, 2\n\n", "yaml", 2),
            ("a = [1,\n2\n", "toml", 2),
            // As old Macs ended their lines.
            ("{\r  \"a\": 1,\r  window\r}", "json", 3),
        ] {
            let (_, e) = read(text.as_bytes(), format).unwrap_err();
            assert!(e.contains(&format!(": line {line}: ")), "{format}: {e}");
        }
        let (_, e) = read(b"[window]\nwidth = 1280\nstart = [1 2]\n", "toml").unwrap_err();
        assert!(e.starts_with("This file can't be read as TOML: line 3: "), "{e}");
        assert!(read(b"\xFF\xFF", "json").is_err());
    }

    /// Why a file has no tree is said in the interface's language; jaq's words go in as jaq gives them, and a stop
    /// keeps its plain word, which the window says in its own.
    #[test]
    fn why_a_file_has_no_tree_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::UnknownFormat("ini".into()),
                Error::TooBig,
                Error::NotUtf8,
                Error::NotUtf16,
                Error::Unreadable {
                    format: "JSON".into(),
                    line: Some(2),
                    error: "value expected".into(),
                },
                Error::Commented(3),
                Error::FileMemory,
                Error::FilterMemory,
                Error::TooSlow,
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[4].contains("2: value expected"), "{}", said[4]);
        assert_eq!(speaking(Language::Pseudo, || Error::Stopped.to_string()), "cancelled");
    }

    /// A filter stopped for taking too long counts the seconds it had through the language's forms for a count, not
    /// with an English plural written in the sentence, so the pseudo-language words the count apart from it.
    #[test]
    fn a_slow_filter_counts_its_seconds_in_the_languages_forms() {
        use glint_model::i18n::{Language, speaking};
        let (said, ten) = speaking(Language::Pseudo, || (Error::TooSlow.to_string(), plural(10, "second")));
        assert!(said.contains(&ten), "{said}");
        assert_eq!(
            speaking(Language::En, || Error::TooSlow.to_string()),
            "The filter was stopped after 10 seconds."
        );
    }

    /// The worker is a process of its own: it says why a file can't be read in the language it is asked in, which
    /// is the interface's when the question is made.
    #[test]
    fn the_worker_says_why_in_the_language_it_is_asked_in() {
        use glint_model::i18n::{Language, speaking};
        let dir = std::env::temp_dir().join(format!("glint-jq-language-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.json");
        std::fs::write(&path, b"[1] {").unwrap();
        let ask = speaking(Language::Pseudo, || Ask::new(path, "json".into()));
        assert_eq!(ask.language, "qps-ploc");
        let question = format!("{}\n", serde_json::to_string(&ask).unwrap());
        let mut out = Vec::new();
        let why = answer(&mut question.as_bytes(), &mut out).unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        let (words, line) = heard(&why);
        assert!(words.starts_with('[') && words.ends_with(']'), "{words}");
        assert_eq!(line, Some(1));
        assert_eq!(out, b"[1]\n", "the documents before it stay");
    }

    /// The tree's view goes to the line that is wrong, so its number comes beside the words.
    #[test]
    fn the_worker_tells_the_line_that_its_words_are_about() {
        let why = |line| Error::Unreadable {
            format: "JSON".into(),
            line,
            error: "value expected".into(),
        };
        let words = "This file can't be read as JSON: line 12: value expected";
        assert_eq!(heard(&told(&why(Some(12)))), (words, Some(12)));
        let words = "This file can't be read as JSON: value expected";
        assert_eq!(heard(&told(&why(None))), (words, None));
        // Nothing is wrong with a comment, and the text is seen from its start.
        assert_eq!(heard(&told(&Error::Commented(3))).1, None);
        // Words of more than one line are words.
        assert_eq!(heard("one\ntwo"), ("one\ntwo", None));
    }

    /// A file whose name has an unpaired surrogate is asked for as it is: the ask's text can't hold it, its
    /// UTF-16 units can.
    #[test]
    fn a_file_named_with_an_unpaired_surrogate_is_asked_for_as_it_is() {
        let dir = std::env::temp_dir().join(format!("glint-jq-surrogate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::testing::name_with("a", 0xD800, ".json"));
        std::fs::write(&path, b"{\"a\": 1}").unwrap();
        let ask = Ask::new(path, "json".into());
        let question = format!("{}\n", serde_json::to_string(&ask).unwrap());
        let mut out = Vec::new();
        answer(&mut question.as_bytes(), &mut out).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(out, b"{\"a\":1}\n");
    }

    #[test]
    fn makes_jaqs_nan_and_infinity_json() {
        assert_eq!(json_safe("[NaN,Infinity,-Infinity,1]"), "[null,null,null,1]");
        assert_eq!(
            json_safe(r#"{"NaN":"Infinity \" NaN","x":NaN}"#),
            r#"{"NaN":"Infinity \" NaN","x":null}"#
        );
        assert_eq!(json_safe(r#""a\\""#), r#""a\\""#);
        assert_eq!(json_safe("123"), "123");
    }

    /// A file that another program holds is the query's own error, with the system's code in it, which the preview has
    /// words for.
    #[test]
    fn a_locked_file_is_an_error_of_reading_and_not_the_workers_words() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("glint-jq-locked-{}.json", std::process::id()));
        std::fs::write(&path, b"{}").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path);
        let asked = query(path.clone(), "json".into(), ".", &Slot::default());
        drop(held);
        let _ = std::fs::remove_file(&path);
        assert!(
            matches!(&asked, Err(Error::Io(error)) if error.raw_os_error() == Some(32)),
            "{asked:?}"
        );
    }

    /// A process that waits for a line on its standard input, in a job with a query's limits, as a query's worker
    /// would be. The input is kept open so that only its job ends it.
    fn waiting_worker() -> (std::process::Child, std::process::ChildStdin, Job) {
        let mut child = Command::new("cmd")
            .args(["/c", "set /p line="])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let job = Job::limited(MEMORY).unwrap();
        job.assign(&child).unwrap();
        (child, input, job)
    }

    /// Whether `child` ends within 10 seconds.
    fn ends(child: &mut std::process::Child) -> bool {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            if child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// Whether `child` is still running after a while, long enough for its job's closing to have ended it.
    fn still_runs(child: &mut std::process::Child) -> bool {
        std::thread::sleep(Duration::from_millis(300));
        child.try_wait().unwrap().is_none()
    }

    /// The preview pane and Quick Look each have a slot, and a query or a stop in one never ends the other's.
    #[test]
    fn a_query_or_a_stop_in_one_slot_never_ends_another_slots() {
        let (pane, quick_look) = (Slot::default(), Slot::default());
        let (mut child, _input, job) = waiting_worker();
        let first = pane.hold(job);
        let (mut other, _other_input, other_job) = waiting_worker();
        let second = quick_look.hold(other_job);
        quick_look.stop();
        assert!(ends(&mut other), "a stop ends its own slot's query");
        assert!(!quick_look.release(second));
        quick_look.hold(Job::limited(MEMORY).unwrap());
        assert!(
            still_runs(&mut child),
            "a query or a stop in another slot ended this one"
        );
        assert!(pane.release(first), "the query is still its slot's");
        assert!(ends(&mut child), "done, its job closes");
    }

    /// In its own slot, a newer query ends the one under way, and a stop ends the newer one.
    #[test]
    fn a_newer_query_or_a_stop_ends_the_one_in_its_slot() {
        let slot = Slot::default();
        let (mut child, _input, job) = waiting_worker();
        let first = slot.hold(job);
        let (mut newer, _newer_input, newer_job) = waiting_worker();
        let second = slot.hold(newer_job);
        assert!(ends(&mut child), "the newer query ended it");
        assert!(!slot.release(first));
        assert!(still_runs(&mut newer));
        slot.stop();
        assert!(ends(&mut newer));
        assert!(!slot.release(second));
        slot.stop();
    }
}
