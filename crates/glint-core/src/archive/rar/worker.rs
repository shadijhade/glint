//! The process that reads RAR archives: Glint itself, started with `--rar-worker`. It reads one [`Ask`] from its
//! standard input, answers it in frames on its standard output and exits, before anything of the app starts (main.rs).
//!
//! An archive can ask for gigabytes of memory, or hold what makes the reader (reader.rs) fail: here that ends the
//! worker, and Glint reports that archive as damaged. Before it reads an archive, the worker gives up the right to
//! change the person's files ([`lower_integrity`]). Its job ends it with Glint, lets it start no other program and caps
//! its memory ([`MEMORY`]).
//!
//! Glint doesn't trust what the worker says either. Each frame has a size limit, and anything unexpected ends the read
//! as if the worker had stopped.

use super::super::{Damage, Failure};
use super::reader;
use crate::said;
use glint_model::english;
use glint_win::job_objects::Job;
use glint_win::security::lower_integrity;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::io::{self, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

const WORKER_ARG: &str = "--rar-worker";
/// Room for the largest dictionary the reader uses (4 GB), and for what it needs beside it.
const MEMORY: usize = 5 << 30;
/// The most a frame holds: of an entry's data, or of anything else, as JSON (a header with the longest name and link
/// target the reader gives is well under it).
const MAX_FRAME: usize = 1 << 20;
/// A frame's first byte: what it holds.
const DATA: u8 = 0;
const SAY: u8 = 1;

/// What the worker is asked.
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Ask {
    /// The archive's first volume, as Windows' UTF-16, which a file's name need not be valid in.
    pub path: Vec<u16>,
    /// The archive's password, encrypted for the person's own programs (`Secret::to_hand_over`).
    pub password: Option<Vec<u8>>,
    pub what: What,
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) enum What {
    /// Every header.
    List,
    /// The data of these headers: their places in the archive, in order. In a solid archive everything before them
    /// is decompressed too.
    Read { headers: Vec<usize>, solid: bool },
}

/// What the worker says, beside an entry's data.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub(super) enum Say {
    /// Listing: the archive is open.
    Opened {
        solid: bool,
    },
    NotOpened(Trouble),
    Header(Header),
    /// An entry's data follows: its place in the ask's headers.
    Begin(usize),
    /// That entry is done, well or not. While listing: the file of the last header can't be skipped.
    End(Option<Trouble>),
    /// Bytes decompressed to reach what's wanted.
    Through(u64),
    /// The ask is answered, or why it couldn't be any further.
    Done(Option<Trouble>),
}

/// Why an archive, or a file in it, can't be read.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub(super) enum Trouble {
    /// It has a password, and none was given.
    NoPassword,
    /// It has another password than the one given.
    WrongPassword,
    /// What came out isn't what went in, by its checksum.
    Checksum,
    NotRar,
    /// The volume it goes on in isn't there: that volume's name.
    NoVolume(String),
    /// It takes more memory than there is.
    NoMemory,
    /// It has more headers than are read: how many are.
    TooMany(usize),
    /// Windows can't read the archive: its error.
    Windows(i32),
    /// It's damaged, or packed in a way the reader doesn't know: the reader's words.
    Damaged(String),
}

/// A file or folder of the archive, by its header.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub(super) struct Header {
    /// Its path, with Windows' separators.
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub packed: u64,
    /// When it was changed, in milliseconds since 1970 (0 when the archive doesn't say).
    pub modified: i64,
    /// Windows' attributes. Of one from elsewhere, only whether nobody may write it.
    pub attrs: u32,
    pub encrypted: bool,
    /// Whether it begins in a volume before the first one there is.
    pub begins_before: bool,
    pub link: Option<Link>,
}

/// What an entry points at instead of having data of its own (RAR 5).
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub(super) enum Link {
    /// A symlink or junction, and its target as the archive has it.
    To(String),
    /// A hard link to another entry, or a copy of it: that entry's name.
    Same(String),
}

/// Writes a frame. Headers come by the thousand and wait for the buffer to fill; the rest goes at once.
///
/// # Errors
///
/// When `out` can't be written to, or `what` can't be encoded.
pub(super) fn say(out: &mut dyn Write, what: &Say) -> io::Result<()> {
    frame(out, SAY, &serde_json::to_vec(what)?)?;
    if matches!(what, Say::Header(_)) {
        Ok(())
    } else {
        out.flush()
    }
}

/// Writes an entry's data, in as many frames as it takes.
///
/// # Errors
///
/// When `out` can't be written to.
pub(super) fn data(out: &mut dyn Write, bytes: &[u8]) -> io::Result<()> {
    for piece in bytes.chunks(MAX_FRAME) {
        frame(out, DATA, piece)?;
    }
    out.flush()
}

/// Writes one frame: its `kind`, the length of `bytes`, and `bytes`.
///
/// # Errors
///
/// When `out` can't be written to, or `bytes` is longer than a frame's length can say.
fn frame(out: &mut dyn Write, kind: u8, bytes: &[u8]) -> io::Result<()> {
    out.write_all(&[kind])?;
    let len = u32::try_from(bytes.len()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    out.write_all(&len.to_le_bytes())?;
    out.write_all(bytes)
}

/// A frame, read.
pub(super) enum Frame {
    Data(Vec<u8>),
    Say(Say),
}

/// Reads one frame from `from`.
///
/// # Errors
///
/// When `from` ends or can't be read, the frame is longer than `MAX_FRAME` or of a kind that isn't known, or what it
/// says can't be decoded.
fn read_frame(from: &mut impl Read) -> io::Result<Frame> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let [kind, len @ ..] = head;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len];
    from.read_exact(&mut bytes)?;
    match kind {
        DATA => Ok(Frame::Data(bytes)),
        SAY => Ok(Frame::Say(serde_json::from_slice(&bytes)?)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// What a worker that stopped, or said something it shouldn't have, means for what was being read.
pub(super) fn stopped() -> Failure {
    Failure::Damaged(Damage::Senseless)
}

/// A worker, answering. Dropping it ends it and waits until it's gone, so the archive can then be moved or deleted.
pub(super) struct Worker {
    /// What it says; closed before it's waited for.
    from: Option<BufReader<Box<dyn Read + Send>>>,
    run: Run,
}

enum Run {
    Process {
        child: Child,
        /// Ends the worker if Glint does.
        _job: Job,
    },
    /// The same answer from a thread of the tests' own process: some read thousands of damaged archives, and
    /// starting a process for each would take minutes.
    #[cfg(test)]
    Thread(Option<std::thread::JoinHandle<()>>),
}

impl Worker {
    /// Starts a worker for `ask`: a process of its own (in the tests, a thread).
    ///
    /// # Errors
    ///
    /// When the process can't be started or asked.
    pub(super) fn start(ask: &Ask) -> Result<Worker, Failure> {
        #[cfg(test)]
        if !tests::IN_A_PROCESS.get() {
            return Worker::thread(ask.clone()).map_err(|e| Failure::NoRarReader(Arc::new(e)));
        }
        let started = command().and_then(|command| Worker::process(command, ask));
        #[cfg(test)]
        let started = started.map(Worker::past_the_runner);
        started.map_err(|e| Failure::NoRarReader(Arc::new(e)))
    }

    /// Starts `command` as a worker in a job of its own, and asks it `ask`.
    ///
    /// # Errors
    ///
    /// When the process can't be started, put in its job or written to.
    fn process(mut command: Command, ask: &Ask) -> io::Result<Worker> {
        let asked = serde_json::to_vec(ask)?;
        crate::proc::no_window(&mut command);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // In its job before it's asked: it does nothing until then.
        let job = match Job::limited(MEMORY).and_then(|job| job.assign(&child).map(|()| job)) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(io::Error::other(windows::core::Error::from(e)));
            }
        };
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            // For translators: why the process that reads RAR archives couldn't start, after "Glint couldn't start the
            // process that reads RAR archives:".
            return Err(io::Error::other(said(
                english!("it has no pipes to answer through"),
                &[],
            )));
        };
        let worker = Worker::reading(stdout, Run::Process { child, _job: job });
        // Closing the pipe, as `stdin` drops, ends the ask.
        stdin.write_all(&asked)?;
        Ok(worker)
    }

    /// A worker that answers `ask` from a thread of this process.
    ///
    /// # Errors
    ///
    /// When the pipe to it can't be made.
    #[cfg(test)]
    fn thread(ask: Ask) -> io::Result<Worker> {
        let (from, to) = io::pipe()?;
        let thread = std::thread::spawn(move || drop(reader::answer(&ask, to)));
        Ok(Worker::reading(from, Run::Thread(Some(thread))))
    }

    fn reading(from: impl Read + Send + 'static, run: Run) -> Worker {
        Worker {
            from: Some(BufReader::with_capacity(64 << 10, Box::new(from))),
            run,
        }
    }

    /// The next thing it says.
    ///
    /// # Errors
    ///
    /// When the worker has stopped, or what it said can't be read.
    pub(super) fn next(&mut self) -> Result<Frame, Failure> {
        self.from
            .as_mut()
            .and_then(|from| read_frame(from).ok())
            .ok_or_else(stopped)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.from = None;
        match &mut self.run {
            Run::Process { child, .. } => {
                let _ = child.kill();
                let _ = child.wait();
            }
            #[cfg(test)]
            Run::Thread(thread) => {
                let _ = thread.take().map(std::thread::JoinHandle::join);
            }
        }
    }
}

/// Glint, as the worker.
///
/// # Errors
///
/// When Glint's own path can't be found.
fn command() -> io::Result<Command> {
    let exe = std::env::current_exe()?;
    let mut command = Command::new(exe);
    #[cfg(not(test))]
    command.arg(WORKER_ARG);
    #[cfg(test)]
    tests::as_the_worker(&mut command, "answer");
    Ok(command)
}

/// Glint started as the RAR reader: its exit code once it has answered, `None` when it was started as something else.
pub(crate) fn worker() -> Option<i32> {
    (std::env::args_os().nth(1).as_deref() == Some(OsStr::new(WORKER_ARG))).then(run)
}

fn run() -> i32 {
    if lower_integrity().is_err() {
        return 3;
    }
    let mut asked = Vec::new();
    let ask = io::stdin()
        .lock()
        .read_to_end(&mut asked)
        .and_then(|_| Ok(serde_json::from_slice::<Ask>(&asked)?));
    let Ok(ask) = ask else {
        return 2;
    };
    let out = io::BufWriter::with_capacity(64 << 10, io::stdout());
    match reader::answer(&ask, out) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::cell::Cell;
    use std::path::{Path, PathBuf};

    thread_local! {
        /// Whether the workers this thread starts are processes.
        pub(in crate::archive::rar) static IN_A_PROCESS: Cell<bool> = const { Cell::new(false) };
    }

    /// What the worker test does when another test starts it (below).
    const ROLE: &str = "GLINT_TEST_RAR_WORKER";
    /// Where the worker test's answer starts: the test runner prints lines of its own first.
    const START: &[u8] = b"\0the worker's answer\0";

    /// Makes `command`, which runs the tests' own program, run [`worker_process`] alone, doing `role`.
    pub(super) fn as_the_worker(command: &mut Command, role: &str) {
        command
            .args(["--exact", "--ignored", "archive::rar::worker::tests::worker_process"])
            .env(ROLE, role);
    }

    /// The worker the tests below start: not a test of its own, so it does nothing when run as one.
    #[test]
    #[ignore = "the process other tests start"]
    fn worker_process() {
        let Ok(role) = std::env::var(ROLE) else {
            return;
        };
        io::stdout().write_all(START).unwrap();
        let code = match role.as_str() {
            "answer" => run(),
            "crash" => {
                io::stdout().write_all(&[SAY, 200]).unwrap();
                io::stdout().flush().unwrap();
                std::process::abort()
            }
            _ => {
                lower_integrity().unwrap();
                let file = PathBuf::from(role);
                let tried = [
                    std::fs::read(&file).is_ok(),
                    std::fs::write(&file, "changed").is_ok(),
                    std::fs::write(file.with_extension("new"), "new").is_ok(),
                    std::fs::remove_file(&file).is_ok(),
                    Command::new("cmd.exe").args(["/c", "exit"]).status().is_ok(),
                ];
                data(&mut io::stdout(), &tried.map(u8::from)).unwrap();
                0
            }
        };
        std::process::exit(code);
    }

    /// Starts the worker test doing `role`, past what the test runner prints first.
    fn started(role: &str) -> Worker {
        let mut command = Command::new(std::env::current_exe().unwrap());
        as_the_worker(&mut command, role);
        let ask = Ask {
            path: Vec::new(),
            password: None,
            what: What::List,
        };
        Worker::process(command, &ask).unwrap().past_the_runner()
    }

    impl Worker {
        /// This worker, past what the test runner prints before its answer.
        pub(super) fn past_the_runner(mut self) -> Worker {
            let from = self.from.as_mut().unwrap();
            let (mut seen, mut byte) = (Vec::new(), [0]);
            while !seen.ends_with(START) {
                from.read_exact(&mut byte).unwrap();
                seen.push(byte[0]);
            }
            self
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-rar-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Why the process that reads RAR archives couldn't start is said in the interface's language, with Windows' words
    /// in it as Windows gave them, and Windows' error is kept as the cause.
    #[test]
    fn why_the_worker_couldnt_start_is_said_in_the_language() {
        use glint_model::i18n::{Language, speaking};
        let failure = Failure::NoRarReader(Arc::new(io::Error::from_raw_os_error(5)));
        let said = speaking(Language::Pseudo, || failure.to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        let windows = crate::fsx::words(&io::Error::from_raw_os_error(5));
        assert!(said.contains(&windows), "{said}");
        let cause = std::error::Error::source(&failure).and_then(|e| e.downcast_ref::<io::Error>());
        assert_eq!(cause.and_then(io::Error::raw_os_error), Some(5));
    }

    #[test]
    fn a_crash_in_the_worker_is_an_error_here() {
        let mut worker = started("crash");
        let error = worker.next().err().unwrap();
        assert!(matches!(error, Failure::Damaged(_)), "{error:?}");
    }

    #[test]
    fn the_worker_reads_but_cannot_change_files_or_start_programs() {
        let dir = scratch("restricted");
        let file = dir.join("file.txt");
        std::fs::write(&file, "as it was").unwrap();
        let Ok(Frame::Data(tried)) = started(file.to_str().unwrap()).next() else {
            panic!("no answer");
        };
        assert_eq!(tried, [1, 0, 0, 0, 0], "read, write, make, delete, start a program");
        assert_eq!(std::fs::read(&file).unwrap(), b"as it was");
        assert!(!Path::new(&file.with_extension("new")).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn frames_come_back_as_they_went() {
        let mut out = Vec::new();
        let unpacked: Vec<u8> = (0..MAX_FRAME + 3).map(|n| n.to_le_bytes()[0]).collect();
        let done = Say::Done(Some(Trouble::NoVolume("a.part2.rar".into())));
        data(&mut out, &unpacked).unwrap();
        say(&mut out, &done).unwrap();
        let mut from = out.as_slice();
        let mut back = Vec::new();
        for _ in 0..2 {
            let Frame::Data(piece) = read_frame(&mut from).unwrap() else {
                panic!("not data");
            };
            back.extend(piece);
        }
        assert_eq!(back, unpacked, "in two frames");
        assert!(matches!(read_frame(&mut from).unwrap(), Frame::Say(said) if said == done));
        assert!(read_frame(&mut from).is_err(), "nothing after");
    }

    #[test]
    fn a_frame_too_long_unknown_or_cut_off_is_an_error() {
        let long = (u32::try_from(MAX_FRAME).unwrap() + 1).to_le_bytes();
        let too_long: Vec<u8> = [DATA].into_iter().chain(long).chain(vec![0; MAX_FRAME + 1]).collect();
        assert!(read_frame(&mut too_long.as_slice()).is_err(), "too long");
        assert!(read_frame(&mut [9, 0, 0, 0, 0].as_slice()).is_err(), "unknown");
        assert!(read_frame(&mut [DATA, 2, 0, 0, 0, 7].as_slice()).is_err(), "cut off");
        assert!(
            read_frame(&mut [SAY, 2, 0, 0, 0, b'{', b'}'].as_slice()).is_err(),
            "nothing it says"
        );
    }

    /// A frame as a worker that went wrong might send it: of any kind, saying any length, with bytes that may be
    /// fewer or more, and a body that may be one of the worker's messages.
    fn any_frame() -> impl Strategy<Value = Vec<u8>> {
        let said = prop::sample::select(&[r#"{"Through":5}"#, r#"{"Begin":0}"#, r#"{"Done":null}"#, "{}", "["][..]);
        let body = prop_oneof![
            prop::collection::vec(any::<u8>(), 0..48),
            said.prop_map(|text| text.as_bytes().to_vec()),
        ];
        let len = prop_oneof![0u32..64, any::<u32>()];
        (
            prop_oneof![prop::sample::select(&[DATA, SAY][..]), any::<u8>()],
            len,
            body,
        )
            .prop_map(|(kind, len, body)| {
                let mut frame = vec![kind];
                frame.extend(len.to_le_bytes());
                frame.extend(body);
                frame
            })
    }

    proptest! {
        #[test]
        fn frames_of_any_bytes_are_read_or_refused(frames in prop::collection::vec(any_frame(), 0..6)) {
            let bytes = frames.concat();
            let mut from = bytes.as_slice();
            // Each frame read takes at least its kind and length, so this ends.
            while read_frame(&mut from).is_ok() {}
        }

        #[test]
        fn a_data_frame_gives_back_its_bytes(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
            let mut out = Vec::new();
            data(&mut out, &bytes).unwrap();
            let back = read_frame(&mut out.as_slice());
            if bytes.is_empty() {
                // No bytes go in no frame.
                prop_assert!(back.is_err());
            } else {
                prop_assert!(matches!(back, Ok(Frame::Data(ref back)) if *back == bytes));
            }
        }
    }
}
