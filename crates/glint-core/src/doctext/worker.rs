//! The worker processes that read documents. Each is Glint started with --doc-worker, which reads a question a line
//! on its standard input (a line of JSON: a document's path, and the language to say why it can't be read in) and
//! answers each with a line of JSON.

use super::pdf::Pdf;
use super::reading::{self, Reading};
use super::{Error, Lines, MAX_FILE, read};
use crate::host::async_runtime::spawn_blocking;
use crate::said;
use crate::text_search::text_current;
use glint_model::english;
use glint_model::i18n::{self, Language, speaking};
use glint_model::page_text::PageText;
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::job_objects::Job;
use glint_win::memory::{Wiping, wipe_stack};
use glint_win::security::secret::Secret;
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const WORKER_ARG: &str = "--doc-worker";
/// How long a worker may take for an answer.
const TIMEOUT: Duration = Duration::from_secs(30);
const MEMORY: usize = 1 << 30;
/// How many workers may end on one PDF.
const MOST_ENDED: usize = 3;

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
    /// Asks for this page of a PDF, the first being 0, in place of the document's lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<usize>,
    /// Asks for the document as Markdown, in place of its lines.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    as_markdown: bool,
    /// What opens that PDF if it is locked, encrypted for the person's own programs (`Secret::to_hand_over`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password: Option<Vec<u8>>,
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
            page: None,
            as_markdown: false,
            password: None,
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
    /// What is written on the page asked for, and where.
    #[serde(default, skip_serializing_if = "PageText::is_empty")]
    page: PageText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reading: Option<Reading>,
    #[serde(default)]
    error: Option<String>,
}

/// Glint started as a document reader: answers each question on its standard input (a line of JSON), until its input
/// ends; before anything of the app starts (main.rs).
pub fn worker() -> Option<i32> {
    if std::env::args_os().nth(1).as_deref() != Some(OsStr::new(WORKER_ARG)) {
        return None;
    }
    answer_all(say);
    Some(0)
}

/// Answers each question on the standard input through `say`, until there are no more or nobody listens.
fn answer_all(mut say: impl FnMut(&Answer) -> io::Result<()>) {
    let mut open = None;
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        if say(&answer(&line, &mut open)).is_err() {
            break;
        }
    }
}

/// Writes `answer` to the standard output.
///
/// # Errors
///
/// When nobody reads it.
fn say(answer: &Answer) -> io::Result<()> {
    let mut json = serde_json::to_vec(answer)?;
    json.push(b'\n');
    let mut out = io::stdout().lock();
    out.write_all(&json)?;
    out.flush()
}

/// The answer to the question `line`: the document's lines or one of its pages, or why not in the language the question
/// names. `open` is the PDF the last page was asked of, which the next one is too.
fn answer(line: &str, open: &mut Option<(PathBuf, Pdf)>) -> Answer {
    let answer = serde_json::from_str::<Ask>(line)
        .map_err(|e| e.to_string())
        .and_then(|ask| {
            let language = Language::from_code(&ask.language).unwrap_or(Language::En);
            let answer = match ask.page {
                // Some words of it are Glint's own.
                None if ask.as_markdown => speaking(language, || reading::read(&ask.path())).map(|reading| Answer {
                    reading: Some(reading),
                    ..Answer::default()
                }),
                None => read(&ask.path()).map(|lines| Answer {
                    lines,
                    ..Answer::default()
                }),
                Some(page) => read_page(ask.path(), ask.password, page, open).map(|page| Answer {
                    page,
                    ..Answer::default()
                }),
            };
            answer.map_err(|e| speaking(language, || e.to_string()))
        });
    answer.unwrap_or_else(|error| Answer {
        error: Some(error),
        ..Answer::default()
    })
}

/// What is written on the page `page` of the PDF at `path`, which is `open` already or is from now on, with `password` as it
/// was handed over.
///
/// # Errors
///
/// When the file can't be read, is too big or is no PDF that can be read, or the password isn't one that was handed over.
fn read_page(
    path: PathBuf,
    password: Option<Vec<u8>>,
    page: usize,
    open: &mut Option<(PathBuf, Pdf)>,
) -> Result<PageText, Error> {
    let pdf = match open {
        Some((of, pdf)) if *of == path => pdf,
        _ => {
            if std::fs::metadata(&path)?.len() > MAX_FILE {
                return Err(Error::TooBig);
            }
            // The PDF reader makes copies of the password.
            let wiping = password.is_some().then(Wiping::start);
            let password = password.map(|sealed| Secret::received(sealed).reveal()).transpose();
            let password = password.map_err(windows_error)?;
            let pdf = Pdf::open(&path, password.as_deref().unwrap_or_default());
            if wiping.is_some() {
                wipe_stack();
            }
            &mut open.insert((path, pdf?)).1
        }
    };
    // The words that are missing from a broken page would be taken for words it doesn't have.
    let page = pdf.page(page).filter(|page| !page.broken);
    Ok(page.map(|page| page.text).unwrap_or_default())
}

/// What Windows says of a password that it couldn't encrypt or decrypt.
fn windows_error(error: CallError) -> io::Error {
    windows::core::Error::from(error).into()
}

/// Why a worker process gave no lines for a document.
#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    /// The worker process couldn't be started.
    #[error(transparent)]
    Start(io::Error),
    /// The worker couldn't read the document. It sends its [`Error`] as text.
    #[error("{0}")]
    Unread(String),
    /// The worker ended, took too long, or its search stopped.
    #[error("{}", said(english!("The document reader couldn't read it"), &[]))]
    Ended,
}

/// Reads the document at `path` as Markdown, one of those in [`READABLE`](super::READABLE). A worker process reads it,
/// so a hostile document doesn't put the app at risk. `goes_on` is asked all the while, and the reading ends when it
/// says no.
///
/// # Errors
///
/// When the document's file can't be opened, is too big ([`Error::TooBig`]) or locked ([`Error::Locked`]), and with
/// [`Error::Worker`] when a worker can't be started, can't read it, ended on it, took too long or was told to stop.
pub async fn read_markdown(path: PathBuf, goes_on: impl Fn() -> bool + Send + 'static) -> Result<Reading, Error> {
    let reading = spawn_blocking(move || {
        if !reading::has_something(&path)? {
            return Ok(Reading::default());
        }
        let mut reader = Reader::start().map_err(WorkerError::Start)?;
        reader.ask(&Ask {
            as_markdown: true,
            ..Ask::new(&path)
        })?;
        Ok(reader.answer(goes_on)?.reading.unwrap_or_default())
    });
    reading.await?
}

/// The pages of a PDF, each read when it is asked for: what is written on it, and where. A worker process reads them, so
/// a hostile document doesn't put the app at risk. It is started for the first page, keeps the document open for the
/// next ones, and ends with this.
pub struct PdfPages {
    path: PathBuf,
    /// What opens it, if it is locked.
    password: Option<Secret>,
    reader: Option<Reader>,
    /// How many workers ended on it.
    ended: usize,
}

impl PdfPages {
    /// The pages of the PDF at `path`, with the password that opens it if it is locked. Nothing is read yet.
    #[must_use]
    pub fn new(path: PathBuf, password: Option<Secret>) -> Self {
        Self {
            path,
            password,
            reader: None,
            ended: 0,
        }
    }

    /// What is written on a page, the first being 0. `goes_on` is asked all the while, and the reading ends when it says
    /// no.
    ///
    /// A page that the document doesn't have is given without any text. So is one whose text can't be read, and one that
    /// the worker ends on or takes too long for.
    ///
    /// # Errors
    ///
    /// When a worker can't be started or given the password ([`WorkerError::Start`]), can't read the document
    /// ([`WorkerError::Unread`]), or when several ended on it or it was told to stop ([`WorkerError::Ended`]).
    pub fn read(&mut self, page: usize, goes_on: impl Fn() -> bool) -> Result<PageText, WorkerError> {
        if self.ended == MOST_ENDED {
            return Err(WorkerError::Ended);
        }
        let password = self.password.as_ref().map(Secret::to_hand_over).transpose();
        let password = password.map_err(|error| WorkerError::Start(windows_error(error)))?;
        let mut reader = match self.reader.take() {
            Some(reader) => reader,
            None => Reader::start().map_err(WorkerError::Start)?,
        };
        let ask = Ask {
            page: Some(page),
            password,
            ..Ask::new(&self.path)
        };
        match reader.read_page(&ask, &goes_on) {
            // The next page is for another worker, whether this one is gone or is still busy.
            Err(WorkerError::Ended) if goes_on() => {
                self.ended += 1;
                Ok(PageText::default())
            }
            Err(WorkerError::Ended) => Err(WorkerError::Ended),
            read => {
                self.reader = Some(reader);
                read
            }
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

/// Glint, as the worker.
///
/// # Errors
///
/// When Glint's own path can't be found.
fn command() -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(not(test))]
    command.arg(WORKER_ARG);
    #[cfg(test)]
    tests::as_the_worker(&mut command);
    Ok(command)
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
        let mut child = command()?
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

    /// A document's lines, or why not, for the search that holds `ticket`. After `Ended` a new one reads the next.
    ///
    /// # Errors
    ///
    /// [`WorkerError::Ended`] when the worker died, took too long or the search stopped; [`WorkerError::Unread`] when
    /// it can't read the document.
    pub(super) fn read(&mut self, path: &Path, ticket: u64) -> Result<Lines, WorkerError> {
        self.ask(&Ask::new(path))?;
        Ok(self.answer(|| text_current(ticket))?.lines)
    }

    /// What is written on the page of a PDF that `ask` asks for. After `Ended` a new one reads the next.
    ///
    /// # Errors
    ///
    /// [`WorkerError::Ended`] when the worker died, took too long or `goes_on` said no; [`WorkerError::Unread`] when it
    /// can't read the document.
    fn read_page(&mut self, ask: &Ask, goes_on: impl Fn() -> bool) -> Result<PageText, WorkerError> {
        self.ask(ask)?;
        Ok(self.answer(goes_on)?.page)
    }

    /// Asks the worker, which reads a question per line of JSON.
    ///
    /// # Errors
    ///
    /// When the worker is gone.
    fn ask(&mut self, ask: &Ask) -> Result<(), WorkerError> {
        let mut line = serde_json::to_vec(ask).map_err(|_| WorkerError::Ended)?;
        line.push(b'\n');
        self.stdin
            .write_all(&line)
            .and_then(|()| self.stdin.flush())
            .map_err(|_| WorkerError::Ended)
    }

    /// The worker's next answer, waited for as long as `goes_on` says so.
    ///
    /// # Errors
    ///
    /// [`WorkerError::Ended`] when there is none, and [`WorkerError::Unread`] when it says why it can't answer.
    fn answer(&mut self, goes_on: impl Fn() -> bool) -> Result<Answer, WorkerError> {
        let started = Instant::now();
        while goes_on() && started.elapsed() < TIMEOUT {
            match self.answers.recv_timeout(Duration::from_millis(100)) {
                Ok(answer) => {
                    // Only the worker's answers are lines of JSON.
                    let Ok(answer) = serde_json::from_str::<Answer>(&answer) else {
                        continue;
                    };
                    return match answer.error {
                        Some(e) => Err(WorkerError::Unread(e)),
                        None => Ok(answer),
                    };
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        Err(WorkerError::Ended)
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
    use crate::doctext::pdf::tests::{locked, written};
    use crate::doctext::tests::zip;
    use crate::host::async_runtime::block_on;
    use std::cell::Cell;

    /// Whether the tests' own program is started as a worker.
    const IS_A_WORKER: &str = "GLINT_TEST_DOC_WORKER";
    /// What a page says on which the worker of these tests ends.
    const ENDS: &str = "the worker ends";
    /// What a page says on which it never answers.
    const HANGS: &str = "the worker hangs";

    /// Makes `command`, which runs the tests' own program, run [`worker_process`] alone.
    pub(super) fn as_the_worker(command: &mut Command) {
        command
            .args(["--exact", "--ignored", "doctext::worker::tests::worker_process"])
            .env(IS_A_WORKER, "1");
    }

    /// Never answers.
    fn hang() -> ! {
        loop {
            std::thread::park();
        }
    }

    /// The worker the tests below start: not a test of its own, so it does nothing when run as one.
    #[test]
    #[ignore = "the process other tests start"]
    fn worker_process() {
        if std::env::var_os(IS_A_WORKER).is_none() {
            return;
        }
        // The test runner can have begun a line.
        io::stdout().write_all(b"\n").unwrap();
        answer_all(|answer| match answer.page.as_str() {
            ENDS => std::process::exit(1),
            HANGS => hang(),
            _ => say(answer),
        });
        std::process::exit(0);
    }

    /// A file named `name` that holds `bytes`, in a folder that is deleted with it.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let dir = std::env::temp_dir().join(format!("glint-doc-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name).with_extension("pdf");
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    /// What is written on the page `page`, as `pages` reads it.
    fn text_of(pages: &mut PdfPages, page: usize) -> String {
        pages.read(page, || true).unwrap().as_str().to_owned()
    }

    #[test]
    fn a_pdfs_pages_are_read_by_a_worker_as_they_are_asked_for() {
        let file = Scratch::new("pages", &written(&["one", "two", "", "four"]));
        let mut pages = PdfPages::new(file.0.clone(), None);
        assert_eq!(text_of(&mut pages, 3), "four");
        // The document is open from the first page on.
        std::fs::remove_file(&file.0).unwrap();
        assert_eq!(
            [0, 1, 2, 3].map(|page| text_of(&mut pages, page)),
            ["one", "two", "", "four"]
        );
        assert_eq!(
            [4, usize::MAX].map(|page| text_of(&mut pages, page)),
            ["", ""],
            "it has no such page"
        );
    }

    #[test]
    fn a_page_the_worker_ends_on_is_given_without_text() {
        let file = Scratch::new("ends", &written(&["one", ENDS, "three"]));
        let mut pages = PdfPages::new(file.0.clone(), None);
        assert_eq!([0, 1, 2].map(|page| text_of(&mut pages, page)), ["one", "", "three"]);
    }

    #[test]
    fn a_pdf_that_ends_one_worker_after_another_is_given_up() {
        let file = Scratch::new("ends-all", &written(&[ENDS]));
        let mut pages = PdfPages::new(file.0.clone(), None);
        for _ in 0..MOST_ENDED {
            assert_eq!(text_of(&mut pages, 0), "");
        }
        let given_up = pages.read(0, || true);
        assert!(matches!(given_up, Err(WorkerError::Ended)), "{given_up:?}");
    }

    #[test]
    fn a_page_is_waited_for_no_longer_than_it_is_wanted() {
        let file = Scratch::new("unwanted", &written(&[HANGS, "two"]));
        let mut pages = PdfPages::new(file.0.clone(), None);
        // More often than workers may end on it, as these are told to.
        for _ in 0..=MOST_ENDED {
            let asked = Cell::new(0);
            let goes_on = || asked.replace(asked.get() + 1) < 2;
            let left = pages.read(0, goes_on);
            assert!(matches!(left, Err(WorkerError::Ended)), "{left:?}");
        }
        assert_eq!(text_of(&mut pages, 1), "two");
    }

    #[test]
    fn a_file_that_is_no_pdf_says_so() {
        let file = Scratch::new("no-pdf", b"only words");
        let read = PdfPages::new(file.0.clone(), None).read(0, || true);
        assert!(matches!(read, Err(WorkerError::Unread(_))), "{read:?}");
    }

    #[test]
    fn a_locked_pdf_is_read_with_its_password() {
        let file = Scratch::new("locked", &locked("secret", &["one", "two"]));
        let read = |password: Option<&str>| {
            let password = password.map(|password| Secret::new(password).unwrap());
            PdfPages::new(file.0.clone(), password).read(1, || true)
        };
        assert_eq!(read(Some("secret")).unwrap().as_str(), "two");
        for password in [None, Some("wrong")] {
            let refused = read(password);
            assert!(matches!(refused, Err(WorkerError::Unread(_))), "{refused:?}");
        }
    }

    #[test]
    fn a_document_is_read_as_markdown_by_a_worker() {
        let dir = std::env::temp_dir().join(format!("glint-doc-markdown-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let [words, slides] = ["a.docx", "a.pptx"].map(|name| dir.join(name));
        let body = "<w:body><w:p><w:r><w:t>*Hello*</w:t></w:r></w:p></w:body>";
        zip(&words, &[("word/document.xml", body)]);
        let relations = r#"<Relationships><Relationship Id="a" Type="x/slide" Target="slide.xml"/></Relationships>"#;
        zip(
            &slides,
            &[
                (
                    "ppt/presentation.xml",
                    r#"<p:sldIdLst><p:sldId r:id="a"/></p:sldIdLst>"#,
                ),
                ("ppt/_rels/presentation.xml.rels", relations),
                ("ppt/slide.xml", "<p:spTree/>"),
            ],
        );
        let read = block_on(read_markdown(words.clone(), || true));
        let unwanted = block_on(read_markdown(words.clone(), || false));
        std::fs::write(&words, [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0]).unwrap();
        let locked = block_on(read_markdown(words.clone(), || true));
        std::fs::write(&words, b"").unwrap();
        let blank = block_on(read_markdown(words, || true));
        // Some words of it are Glint's own.
        let slides = answer_to(&Ask {
            as_markdown: true,
            ..speaking(Language::Pseudo, || Ask::new(&slides))
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read.unwrap().text, r"\*Hello\*");
        assert!(
            matches!(unwanted, Err(Error::Worker(WorkerError::Ended))),
            "{unwanted:?}"
        );
        assert!(matches!(locked, Err(Error::Locked)), "{locked:?}");
        assert_eq!(blank.unwrap(), Reading::default());
        let text = slides.reading.unwrap().text;
        assert!(text.starts_with(r"## \["), "{text}");
    }

    /// What a worker answers to `ask`, the first it is asked.
    fn answer_to(ask: &Ask) -> Answer {
        answer(&serde_json::to_string(ask).unwrap(), &mut None)
    }

    #[test]
    fn a_page_is_answered_with_its_text_and_a_document_with_its_lines() {
        let file = Scratch::new("asked", &written(&["one", "two"]));
        let page = answer_to(&Ask {
            page: Some(1),
            ..Ask::new(&file.0)
        });
        assert_eq!((page.page.as_str(), page.lines.len()), ("two", 0));
        let document = answer_to(&Ask::new(&file.0));
        let lines: Vec<&str> = document.lines.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!((document.page.as_str(), lines), ("", vec!["one", "two"]));
    }

    #[test]
    fn a_page_of_another_document_is_not_taken_from_the_open_one() {
        let [this, other] = ["this", "other"].map(|name| Scratch::new(name, &written(&[name])));
        let mut open = None;
        let texts = [&this, &other, &this].map(|file| {
            let ask = Ask {
                page: Some(0),
                ..Ask::new(&file.0)
            };
            answer(&serde_json::to_string(&ask).unwrap(), &mut open).page
        });
        assert_eq!(texts.each_ref().map(PageText::as_str), ["this", "other", "this"]);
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
            .and_then(|file| file.set_len(MAX_FILE + 1))
            .unwrap();
        let ask = speaking(Language::Pseudo, || Ask::new(&big));
        assert_eq!(ask.language, "qps-ploc");
        let page = Ask {
            page: Some(0),
            ..speaking(Language::Pseudo, || Ask::new(&big))
        };
        let answers = [ask, page].map(|ask| answer_to(&ask));
        let _ = std::fs::remove_dir_all(&dir);
        for answer in answers {
            let why = answer.error.expect("too big to read");
            assert!(why.starts_with('[') && why.ends_with(']'), "{why}");
        }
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
        let answer = answer_to(&Ask::new(&path));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(answer.error, None);
        assert_eq!(answer.lines, vec![("line 1".to_string(), "kept".to_string())]);
    }
}
