//! The process that draws metafiles: Glint itself, started with `--metafile-worker`. It reads an [`Ask`] a line (JSON) on
//! its standard input, and answers each with a line of JSON ([`Answer`]) on its standard output, and the picture's pixels
//! after it. It ends when its input does, and by itself when it is asked nothing for a while ([`IDLE`]), as somebody
//! who goes through many files wants the next one at once.
//!
//! Glint doesn't trust what it says: an answer has a limit, and one that is something else than was asked for ends it.

use super::draw::{Failed, draw, measure};
use super::{Error, LONGEST_SIDE};
use crate::thumbs::Pixels;
use glint_win::job_objects::Job;
use glint_win::security::lower_integrity;
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const WORKER_ARG: &str = "--metafile-worker";
/// How much memory it may have: the largest drawing takes a third of it.
const MEMORY: usize = 1 << 30;
/// How long an answer may take, with the start of a worker for it. The tests' own program is a large one, and a PC that
/// runs many of them at once takes its time to start it.
const TIME: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 10 });
/// How long it may go on after nobody waits for the answer. Most are drawn in less, and then the worker is there for the
/// next file, where another one would take longer to start.
const GRACE: Duration = Duration::from_millis(150);
/// How often it is looked at whether somebody still waits.
const LOOK: Duration = Duration::from_millis(10);
/// How long a worker waits for the next question.
const IDLE: Duration = Duration::from_secs(60);
/// How many workers wait for the next question.
const MOST_IDLE: usize = 2;
/// The most bytes in the line of an answer.
const LONGEST_ANSWER: u64 = 4 << 10;

/// The workers that wait for a question.
static WAITING: Mutex<Vec<Worker>> = Mutex::new(Vec::new());

fn waiting() -> MutexGuard<'static, Vec<Worker>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a worker is asked.
#[derive(Serialize, Deserialize)]
struct Ask {
    /// The metafile's path as UTF-16, which a file's name need not be valid in.
    path: Vec<u16>,
    /// How many pixels to draw it with, from left to right and from top to bottom. `None` to say how large it is.
    pixels: Option<(u32, u32)>,
}

/// What it answers.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
enum Answer {
    /// How wide and high the picture is, in points.
    Size(f64, f64),
    /// It is drawn: its pixels follow, four bytes for each of so many by so many.
    Drawn(u32, u32),
    /// It can't be drawn.
    Failed(Failed),
}

/// An answer and the pixels after it.
type Said = (Answer, Vec<u8>);

/// How wide and high the picture of the metafile at `path` is, in points.
///
/// # Errors
///
/// When the worker can't be started, or can't tell.
pub(super) fn size(path: &Path, wanted: impl Fn() -> bool) -> Result<(f64, f64), Error> {
    match ask(path, None, wanted)? {
        (Answer::Size(width, height), _) if super::is_size(width, height) => Ok((width, height)),
        (Answer::Failed(failed), _) => Err(failed.into()),
        _ => Err(Failed::Broken.into()),
    }
}

/// The metafile at `path`, drawn with `width` by `height` pixels.
///
/// # Errors
///
/// When the worker can't be started, can't draw it or takes too long, or `wanted` said that nobody waits for it.
pub(super) fn drawn(path: &Path, width: u32, height: u32, wanted: impl Fn() -> bool) -> Result<Pixels, Error> {
    match ask(path, Some((width, height)), wanted)? {
        (Answer::Drawn(across, down), bgra) if (across, down) == (width, height) => Ok(Pixels { width, height, bgra }),
        (Answer::Failed(failed), _) => Err(failed.into()),
        _ => Err(Failed::Broken.into()),
    }
}

/// Asks a worker that waits, or a new one.
///
/// # Errors
///
/// As [`drawn`].
fn ask(path: &Path, pixels: Option<(u32, u32)>, wanted: impl Fn() -> bool) -> Result<Said, Error> {
    if !wanted() {
        return Err(Error::Stopped);
    }
    let ask = Ask {
        path: path.as_os_str().encode_wide().collect(),
        pixels,
    };
    let idle = waiting().pop();
    if let Some(worker) = idle {
        match worker.asked(&ask, &wanted) {
            // It was asked nothing for long enough to end just now.
            Err(Error::Ended) => {}
            answer => return answer,
        }
    }
    Worker::start()?.asked(&ask, &wanted)
}

/// A worker process and its pipes. Dropping it (its job) ends it.
struct Worker {
    _job: Job,
    stdin: ChildStdin,
    answers: mpsc::Receiver<Said>,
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

impl Worker {
    /// Starts a worker.
    ///
    /// # Errors
    ///
    /// When this program can't be found or started, or the worker not be held to its limits.
    fn start() -> io::Result<Self> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        let mut child = command()?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
            .spawn()?;
        Self::held(&mut child).inspect_err(|_| {
            let _ = child.kill();
        })
    }

    /// `child` in a job of its own, before it is asked for anything.
    ///
    /// # Errors
    ///
    /// When Windows doesn't make the job.
    fn held(child: &mut Child) -> io::Result<Self> {
        let job = Job::limited(MEMORY).and_then(|job| job.assign(&*child).map(|()| job));
        let job = job.map_err(|e| io::Error::other(windows::core::Error::from(e)))?;
        let pipes = child.stdout.take().zip(child.stdin.take());
        let (stdout, stdin) = pipes.ok_or(io::ErrorKind::BrokenPipe)?;
        let (tx, answers) = mpsc::channel();
        crate::named_thread("metafile-answers", move || {
            let mut from = BufReader::new(stdout);
            #[cfg(test)]
            tests::past_the_runner(&mut from);
            while let Ok(said) = read_answer(&mut from) {
                if tx.send(said).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            _job: job,
            stdin,
            answers,
        })
    }

    /// What it answers to `ask`, waited for as long as `wanted` says so. It is there for the next question then, unless it
    /// is still busy with this one.
    ///
    /// # Errors
    ///
    /// When it ended, took too long, or nobody waits any more.
    fn asked(mut self, ask: &Ask, wanted: impl Fn() -> bool) -> Result<Said, Error> {
        let mut line = serde_json::to_vec(ask).map_err(io::Error::from)?;
        line.push(b'\n');
        let sent = self.stdin.write_all(&line).and_then(|()| self.stdin.flush());
        sent.map_err(|_| Error::Ended)?;
        let answer = self.answer(TIME, wanted)?;
        let mut waiting = waiting();
        if waiting.len() < MOST_IDLE {
            waiting.push(self);
        }
        Ok(answer)
    }

    /// Its next answer.
    ///
    /// # Errors
    ///
    /// When it ended, took longer than `time`, or nobody waits any more.
    fn answer(&self, time: Duration, wanted: impl Fn() -> bool) -> Result<Said, Error> {
        let started = Instant::now();
        let mut unwanted = None;
        loop {
            match self.answers.recv_timeout(LOOK) {
                Ok(said) => return Ok(said),
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Ended),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if started.elapsed() >= time {
                return Err(Error::TooSlow);
            }
            if !wanted() && unwanted.get_or_insert_with(Instant::now).elapsed() >= GRACE {
                return Err(Error::Stopped);
            }
        }
    }
}

/// Reads one answer from `from`, and the pixels after it.
///
/// # Errors
///
/// When `from` ends or can't be read, or it says something that it shouldn't.
fn read_answer(from: &mut impl BufRead) -> io::Result<Said> {
    let mut line = Vec::new();
    from.by_ref().take(LONGEST_ANSWER).read_until(b'\n', &mut line)?;
    let answer = serde_json::from_slice(&line)?;
    let Answer::Drawn(width, height) = answer else {
        return Ok((answer, Vec::new()));
    };
    if width.max(height) > LONGEST_SIDE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut pixels = vec![0; width as usize * height as usize * 4];
    from.read_exact(&mut pixels)?;
    Ok((answer, pixels))
}

/// Writes `answer` and the pixels after it.
///
/// # Errors
///
/// When nobody reads them.
fn say(out: &mut impl Write, (answer, pixels): &Said) -> io::Result<()> {
    let mut line = serde_json::to_vec(answer)?;
    line.push(b'\n');
    out.write_all(&line)?;
    out.write_all(pixels)?;
    out.flush()
}

/// Glint started as what draws metafiles: its exit code once it is done, `None` when it was started as something else.
pub(crate) fn worker() -> Option<i32> {
    (std::env::args_os().nth(1).as_deref() == Some(OsStr::new(WORKER_ARG))).then(|| run(answer))
}

/// Answers each question on the standard input with `answer`.
fn run(answer: impl Fn(&Ask) -> Said) -> i32 {
    // From here on it can't change the person's files, whatever a metafile has it do.
    if lower_integrity().is_err() {
        return 3;
    }
    let (tx, asks) = mpsc::channel();
    crate::named_thread("metafile-asks", move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    while let Ok(line) = asks.recv_timeout(IDLE) {
        let Ok(ask) = serde_json::from_str::<Ask>(&line) else {
            return 2;
        };
        // Nobody listens any more.
        if say(&mut io::stdout().lock(), &answer(&ask)).is_err() {
            break;
        }
    }
    0
}

fn answer(ask: &Ask) -> Said {
    let path = PathBuf::from(OsString::from_wide(&ask.path));
    let answer = match ask.pixels {
        None => measure(&path).map(|(width, height)| (Answer::Size(width, height), Vec::new())),
        Some((width, height)) if width.max(height) > LONGEST_SIDE => Err(Failed::Broken),
        Some((width, height)) => draw(&path, width, height).map(|pixels| (Answer::Drawn(width, height), pixels)),
    };
    answer.unwrap_or_else(|failed| (Answer::Failed(failed), Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::super::testing;
    use super::*;
    use crate::testing::Scratch;

    /// Whether the tests' own program is started as a worker.
    const IS_A_WORKER: &str = "GLINT_TEST_METAFILE_WORKER";
    /// Where the worker's answers start: the test runner prints lines of its own first.
    const START: &[u8] = b"\0the worker's answers\0";
    /// What the worker of these tests ends on, never answers to, and tries to write to.
    const ENDS: &str = "ends.wmf";
    const HANGS: &str = "hangs.wmf";
    const WRITES: &str = "writes.wmf";

    /// Makes `command`, which runs the tests' own program, run [`worker_process`] alone.
    pub(super) fn as_the_worker(command: &mut Command) {
        command
            .args(["--exact", "--ignored", "metafile::worker::tests::worker_process"])
            .env(IS_A_WORKER, "1");
    }

    /// Reads what the test runner prints before the worker's answers.
    pub(super) fn past_the_runner(from: &mut impl Read) {
        let (mut seen, mut byte) = (Vec::new(), [0]);
        while !seen.ends_with(START) && from.read_exact(&mut byte).is_ok() {
            seen.push(byte[0]);
        }
    }

    /// The worker the tests start: not a test of its own, so it does nothing when run as one.
    #[test]
    #[ignore = "the process other tests start"]
    fn worker_process() {
        if std::env::var_os(IS_A_WORKER).is_none() {
            return;
        }
        io::stdout().write_all(START).unwrap();
        let code = run(|ask| {
            let path = PathBuf::from(OsString::from_wide(&ask.path));
            match path.file_name().and_then(OsStr::to_str) {
                Some(ENDS) => std::process::abort(),
                // Far longer than anybody waits for it.
                Some(HANGS) => {
                    std::thread::sleep(TIME * 100);
                    std::process::abort()
                }
                Some(WRITES) => {
                    let tried = [
                        std::fs::write(&path, "changed").is_ok(),
                        std::fs::write(path.with_extension("new"), "new").is_ok(),
                        std::fs::remove_file(&path).is_ok(),
                        Command::new("cmd.exe").args(["/c", "exit"]).status().is_ok(),
                    ];
                    let done = tried.iter().filter(|done| **done).count();
                    (
                        Answer::Size(f64::from(u8::try_from(done).unwrap()) + 1.0, 1.0),
                        Vec::new(),
                    )
                }
                _ => answer(ask),
            }
        });
        std::process::exit(code);
    }

    #[test]
    fn both_kinds_are_drawn_by_a_worker_that_stays_for_the_next_one() {
        let folder = Scratch::new("metafile-worker");
        for (name, bytes) in [("a.wmf", testing::wmf()), ("b.emf", testing::emf())] {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            let pixels = drawn(&path, 20, 10, || true).unwrap();
            assert_eq!((pixels.width, pixels.height, pixels.bgra.len()), (20, 10, 800));
            assert_eq!(pixels.bgra[..4], [0, 0, 255, 255], "{name}");
            // The file is let go of.
            std::fs::remove_file(&path).unwrap();
        }
        let gone = drawn(&folder.path().join("a.wmf"), 20, 10, || true);
        assert!(matches!(gone, Err(Error::Failed(Failed::Broken))), "{gone:?}");
    }

    #[test]
    fn one_that_ends_the_worker_or_isnt_waited_for_leaves_the_next_to_another() {
        let folder = Scratch::new("metafile-ends");
        let ended = drawn(&folder.path().join(ENDS), 20, 10, || true);
        assert!(matches!(ended, Err(Error::Ended)), "{ended:?}");
        let started = Instant::now();
        let stopped = drawn(&folder.path().join(HANGS), 20, 10, || started.elapsed().is_zero());
        assert!(matches!(stopped, Err(Error::Stopped)), "{stopped:?}");
        let path = folder.path().join("a.wmf");
        std::fs::write(&path, testing::wmf()).unwrap();
        assert!(drawn(&path, 20, 10, || true).is_ok());
    }

    #[test]
    fn one_that_never_ends_takes_only_so_long() {
        let mut worker = Worker::start().unwrap();
        let ask = Ask {
            path: OsStr::new(HANGS).encode_wide().collect(),
            pixels: None,
        };
        let line = serde_json::to_string(&ask).unwrap();
        worker.stdin.write_all(format!("{line}\n").as_bytes()).unwrap();
        let answer = worker.answer(Duration::from_millis(300), || true);
        assert!(matches!(answer, Err(Error::TooSlow)), "{answer:?}");
    }

    #[test]
    fn the_worker_cannot_change_files_or_start_programs() {
        let folder = Scratch::new("metafile-writes");
        let path = folder.path().join(WRITES);
        std::fs::write(&path, "as it was").unwrap();
        assert_eq!(size(&path, || true).unwrap(), (1.0, 1.0), "none of them is done");
        assert_eq!(std::fs::read(&path).unwrap(), b"as it was");
    }

    #[test]
    fn an_answer_that_is_none_is_an_error() {
        let read = |bytes: &[u8]| read_answer(&mut &*bytes);
        let whole = read(b"{\"Drawn\":[1,2]}\n12345678").unwrap();
        assert_eq!(whole, (Answer::Drawn(1, 2), b"12345678".to_vec()));
        for bytes in [
            &b""[..],
            b"{\"Drawn\":[1,2]}\n1234567",
            b"{\"Drawn\":[4294967295,4294967295]}\n",
            b"[]\n",
            b"\xff\n",
        ] {
            assert!(read(bytes).is_err(), "{bytes:?}");
        }
        assert!(read(&vec![b' '; 1 << 20]).is_err(), "a line without an end");
    }
}
