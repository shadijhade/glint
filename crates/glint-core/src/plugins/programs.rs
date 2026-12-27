//! The programs that a plugin's code runs. Its manifest names them, and the person agreed to them: nothing holds back what
//! one of them does. Here each ends, with all that it started, once nobody waits for what the plugin does with it. But one
//! that would do harm if it were ended halfway, as many an installer, the code can have go on to its end.

use super::begun::Begun;
use super::input::Input;
use super::talk::Answer;
use crate::fsx::file_error;
use crate::proc::locate;
use crate::shell::find_program;
use crate::{media_tools, named_thread, ordinary, said};
use glint_model::english;
use glint_model::plugins::wire::Failure;
use glint_model::plugins::{Grant, Permission};
use glint_win::job_objects::Job;
use glint_win::process::launch::{Child, Launch, Stream};
use serde_json::json;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};

/// How many run at once for one plugin. The next one waits for its turn.
const MOST_AT_ONCE: usize = 8;

/// How many a plugin can have that it hasn't heard the end of.
const MOST: usize = 256;

/// How much of a program's output is kept for the code, and how much of what it says of errors. It waits for the code
/// once there is so much.
const MOST_KEPT: usize = 1 << 20;

/// How much of it is read at once.
const PIECE: usize = 64 << 10;

/// How long what a program has left running may go on saying something for it.
const AFTER: Duration = Duration::from_secs(2);

/// How often that is waited for with one that goes on to its end, as long as more comes.
const MOST_AFTER: usize = 10;

/// The programs of one plugin.
#[derive(Debug)]
pub(super) struct Programs {
    /// The names of those that it may run.
    may: Vec<String>,
    turns: Arc<Semaphore>,
    pub(super) begun: Begun<Program>,
}

/// What to start. It can't be printed: there can be a key in its environment.
#[derive(Default)]
pub(super) struct About {
    pub(super) program: PathBuf,
    pub(super) args: Vec<String>,
    /// The folder it runs in.
    pub(super) folder: PathBuf,
    /// What it finds in its environment beside what Glint has there.
    pub(super) env: BTreeMap<String, String>,
    /// What it doesn't find there, though Glint may have it.
    pub(super) without: Vec<&'static str>,
    /// Whether it gets something to read.
    pub(super) reads: bool,
    /// Whether it goes on to its end, whoever waits for that.
    pub(super) to_end: bool,
}

/// A program that was started. It ends when this is dropped, unless it goes on to its end.
#[derive(Debug)]
pub(super) struct Program {
    input: Input,
    said: Arc<Said>,
}

/// What a program has said, until the code asks for it.
#[derive(Debug, Default)]
struct Said {
    now: Mutex<Now>,
    /// The code took something, or the program can say no more.
    changed: Condvar,
    /// There is something for the code.
    news: Notify,
}

#[derive(Debug, Default)]
struct Now {
    out: Vec<u8>,
    errors: Vec<u8>,
    /// How many of these two there can be more of.
    open: usize,
    /// How many bytes there were of them in all.
    heard: usize,
    /// Holds the program and all that it starts, which end with this.
    job: Option<Job>,
    /// Whether nothing holds them, so that what it leaves running can keep its pipes open for good.
    is_loose: bool,
    /// What it ended with.
    code: Option<i32>,
    /// Whether nobody wants to hear more.
    is_over: bool,
}

/// What a program writes to.
#[derive(Debug, Clone, Copy)]
enum Pipe {
    Out,
    Errors,
}

impl Programs {
    /// None yet, for a plugin that `may` do this.
    pub(super) fn new(may: &[Permission]) -> Self {
        let name = |grant: &Grant| match grant {
            Grant::Run(name) => Some(name.clone()),
            _ => None,
        };
        Self {
            may: may
                .iter()
                .flat_map(|permission| &permission.grants)
                .filter_map(name)
                .collect(),
            turns: Arc::new(Semaphore::new(MOST_AT_ONCE)),
            begun: Begun::new("program", MOST),
        }
    }

    /// Where the program is that the code calls `name`.
    ///
    /// # Errors
    ///
    /// When the code may not run it, or it isn't on this PC.
    pub(super) fn find(&self, name: &str) -> Result<PathBuf, Failure> {
        if !self.may.iter().any(|one| one.eq_ignore_ascii_case(name)) {
            let why = format!("{name}: nothing in \"may\" lets the plugin run it");
            return Err(Failure::Refused(why));
        }
        find(name).ok_or_else(|| Failure::Said(said(english!("{name} isn't on this PC."), &[("name", name)])))
    }

    /// Whether the program is on this PC that the code calls `name`.
    ///
    /// # Errors
    ///
    /// When the code may not run it.
    pub(super) fn has(&self, name: &str) -> Result<bool, Failure> {
        match self.find(name) {
            Err(Failure::Said(_)) => Ok(false),
            found => found.map(|_| true),
        }
    }

    /// The right to run one more, once there are few enough. It is given back when that has ended.
    pub(super) async fn turn(&self) -> Option<OwnedSemaphorePermit> {
        self.turns.clone().acquire_owned().await.ok()
    }
}

/// The program called `name` on this PC, wherever Glint or Windows has it.
fn find(name: &str) -> Option<PathBuf> {
    // It comes with FFmpeg, and may be there alone.
    if name.eq_ignore_ascii_case("ffprobe") {
        let ffprobe = media_tools::ffprobe().ok()?;
        return Some(ffprobe.get_program().into());
    }
    let anywhere = || {
        let path = std::env::var_os("PATH")?;
        let folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
        find_program(name, &folders)
    };
    locate(name).map(|(program, _)| program).or_else(anywhere)
}

/// Starts `program` with `args` for the person, who sees it and goes on with it. It has nothing to do with the plugin any
/// more.
///
/// # Errors
///
/// When Windows can't start it.
pub(super) fn open_with(program: &Path, args: &[String], item: &Path, folder: &Path) -> Result<(), Failure> {
    let args = args.iter().map(OsStr::new).chain([item.as_os_str()]);
    let started = ordinary::start(apart(program, args, folder));
    started.map(drop).map_err(|error| Failure::Said(file_error(&error)))
}

/// What starts `program` in the folder at `folder`. It has nothing to do with Glint any more then.
pub(super) fn apart(program: &Path, args: impl IntoIterator<Item = impl AsRef<OsStr>>, folder: &Path) -> Launch {
    // What starts a program in a window of its own is often a script, whose console nobody wants to see.
    let is_script = program
        .extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("cmd") || end.eq_ignore_ascii_case("bat"));
    let console = if is_script {
        CREATE_NO_WINDOW
    } else {
        CREATE_NEW_CONSOLE
    };
    Launch {
        program: program.into(),
        args: args.into_iter().map(|arg| arg.as_ref().into()).collect(),
        folder: Some(folder.into()),
        flags: console.0,
        input: Stream::Nothing,
        ..Launch::default()
    }
}

impl Program {
    /// Starts what this is `about`. It gives back its `turn` when it has ended.
    ///
    /// # Errors
    ///
    /// When Windows can't start it, or can't hold it.
    pub(super) fn start(about: About, turn: Option<OwnedSemaphorePermit>) -> Result<Self, Failure> {
        let failed = |error: io::Error| Failure::Said(file_error(&error));
        let without = about.without.into_iter().map(|name| (name.into(), None));
        let with = about
            .env
            .into_iter()
            .map(|(name, value)| (name.into(), Some(value.into())));
        let launch = Launch {
            program: about.program,
            args: about.args.into_iter().map(Into::into).collect(),
            folder: Some(about.folder),
            env: without.chain(with).collect(),
            flags: CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0,
            input: if about.reads { Stream::Pipe } else { Stream::Nothing },
            output: Stream::Pipe,
            errors: Stream::Pipe,
            ..Launch::default()
        };
        let started = ordinary::start(launch).map_err(failed)?;
        let child = started.child;
        let now = Now {
            open: 2,
            job: if about.to_end { None } else { hold(&child)? },
            is_loose: about.to_end,
            ..Now::default()
        };
        let said = Arc::new(Said {
            now: Mutex::new(now),
            ..Said::default()
        });
        said.hear(Pipe::Out, started.output);
        said.hear(Pipe::Errors, started.errors);
        let ends = said.clone();
        named_thread("plugin-program", move || {
            let code = child.wait().ok().and_then(|status| status.code());
            ends.ended(code.unwrap_or(-1));
            drop(turn);
        });
        Ok(Self {
            input: started.input.map_or(Input::none(), Input::to),
            said,
        })
    }

    /// Gives it `bytes` to read, once it has read those before them.
    ///
    /// # Errors
    ///
    /// When it reads nothing more.
    pub(super) async fn write(&self, bytes: Arc<[u8]>) -> Result<(), Failure> {
        let is_taken = self.input.give(bytes).await;
        is_taken
            .then_some(())
            .ok_or_else(|| Failure::Broken("the program reads nothing more".into()))
    }

    /// It has all that there is to read.
    pub(super) fn end(&self) {
        self.input.end();
    }

    /// What it has said since this was last asked, once there is something, and then what it ended with. Whether that was
    /// all comes with it.
    pub(super) async fn read(&self) -> (Answer, bool) {
        let (out, errors, code) = self.hears().await;
        let answer = json!({ "out": out.len(), "code": code });
        ((answer, [out, errors].concat().into()), code.is_some())
    }

    /// What it has said since this was last asked, once there is something: its output, and its errors. Then there is what
    /// it ended with, and nothing more comes.
    pub(super) async fn hears(&self) -> (Vec<u8>, Vec<u8>, Option<i32>) {
        loop {
            if let Some(said) = self.said.take() {
                return said;
            }
            self.said.news.notified().await;
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let mut now = self.said.now();
        now.is_over = true;
        let job = now.job.take();
        drop(now);
        // Ends it, and all that it has started, if anything held them.
        drop(job);
        self.said.changed.notify_all();
    }
}

/// What holds the program `child`, and all that it starts. `None` when that has ended already.
///
/// # Errors
///
/// When Windows can't hold it. It is ended then.
fn hold(child: &Child) -> Result<Option<Job>, Failure> {
    let job = Job::ending().and_then(|job| job.assign(child).map(|()| job));
    if job.is_err() && !child.has_ended() {
        let _ = child.kill();
        return Err(Failure::Broken("Windows can't hold the program".into()));
    }
    Ok(job.ok())
}

impl Said {
    /// Reads what comes `from` a pipe for as long as anybody can write to it.
    fn hear(self: &Arc<Self>, pipe: Pipe, from: Option<impl Read + Send + 'static>) {
        let this = self.clone();
        named_thread("plugin-output", move || {
            if let Some(mut from) = from {
                let mut piece = vec![0; PIECE];
                while let Ok(read @ 1..) = from.read(&mut piece) {
                    let is_wanted = this.add(pipe, piece.get(..read).unwrap_or_default());
                    // One that goes on to its end couldn't, if what it says went nowhere.
                    if !is_wanted && !this.now().is_loose {
                        break;
                    }
                }
            }
            this.now().open -= 1;
            this.changed.notify_all();
            this.news.notify_one();
        });
    }

    /// Adds `bytes` to what there is of this, once there is room. Whether anybody wants more.
    fn add(&self, pipe: Pipe, bytes: &[u8]) -> bool {
        let is_full = |now: &mut Now| now.of(pipe).len() >= MOST_KEPT && !now.is_over;
        let now = self.changed.wait_while(self.now(), is_full);
        let mut now = now.unwrap_or_else(PoisonError::into_inner);
        let is_over = now.is_over;
        if !is_over {
            now.of(pipe).extend_from_slice(bytes);
            now.heard += bytes.len();
        }
        drop(now);
        self.news.notify_one();
        !is_over
    }

    /// The program has ended with this `code`.
    fn ended(&self, code: i32) {
        let is_heard = |now: &mut Now| now.open > 0 && !now.is_over;
        let mut now = self.now();
        let most = if now.is_loose { MOST_AFTER } else { 1 };
        for _ in 0..most {
            let heard = now.heard;
            let waited = self.changed.wait_timeout_while(now, AFTER, is_heard);
            now = waited.unwrap_or_else(PoisonError::into_inner).0;
            // The code can be slow to take what there is.
            if now.heard == heard && now.out.is_empty() && now.errors.is_empty() {
                break;
            }
        }
        now.code = Some(code);
        let job = now.job.take();
        drop(now);
        // Whatever it has left running holds the pipes open, and goes too.
        drop(job);
        self.news.notify_one();
    }

    /// Its output and its errors, and its code once there is nothing of those. `None` while there is nothing at all.
    fn take(&self) -> Option<(Vec<u8>, Vec<u8>, Option<i32>)> {
        let mut now = self.now();
        let (out, errors) = (std::mem::take(&mut now.out), std::mem::take(&mut now.errors));
        let is_all = out.is_empty() && errors.is_empty();
        let code = now.code.filter(|_| is_all && (now.open == 0 || now.is_loose));
        drop(now);
        self.changed.notify_all();
        (!is_all || code.is_some()).then_some((out, errors, code))
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Now {
    const fn of(&mut self, pipe: Pipe) -> &mut Vec<u8> {
        match pipe {
            Pipe::Out => &mut self.out,
            Pipe::Errors => &mut self.errors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime::{block_on, spawn};
    use crate::testing::Scratch;
    use std::fs;
    use std::time::Instant;
    use tokio::time::timeout;

    /// Command Prompt, which does what `line` says.
    fn prompt(line: &str) -> About {
        About {
            program: find("cmd").expect("Windows has it"),
            args: vec!["/d".into(), "/c".into(), line.into()],
            folder: std::env::temp_dir(),
            ..About::default()
        }
    }

    /// All that `program` says, its errors, and its code.
    fn all(program: &Program) -> (String, String, i32) {
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        loop {
            let ((answer, bytes), is_all) = block_on(program.read());
            let length = usize::try_from(answer["out"].as_u64().expect("a number")).expect("a small one");
            let (more, wrong) = bytes.split_at(length);
            out.extend_from_slice(more);
            errors.extend_from_slice(wrong);
            if is_all {
                let code = answer["code"].as_i64().expect("a code");
                let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
                return (text(&out), text(&errors), i32::try_from(code).expect("a code"));
            }
        }
    }

    #[test]
    fn what_a_program_says_comes_with_its_code() {
        let program = Program::start(prompt("echo out& echo wrong>&2& exit 3"), None).expect("it starts");
        assert_eq!(all(&program), ("out\r\n".into(), "wrong\r\n".into(), 3));
        let mut about = prompt("echo %GLINT_TEST%& cd");
        about.env.insert("GLINT_TEST".into(), "a b".into());
        about.folder = PathBuf::from(r"C:\Windows");
        let program = Program::start(about, None).expect("it starts");
        assert_eq!(all(&program).0, "a b\r\nC:\\Windows\r\n");
        // Command Prompt leaves the name as it stands when there is no such thing.
        let mut about = prompt("echo %SystemDrive%");
        about.without = vec!["SystemDrive"];
        let program = Program::start(about, None).expect("it starts");
        assert_eq!(all(&program).0, "%SystemDrive%\r\n");
    }

    #[test]
    fn a_program_reads_what_it_is_given() {
        let mut about = prompt("findstr b");
        about.reads = true;
        let program = Program::start(about, None).expect("it starts");
        for line in ["abc\r\n", "xyz\r\n", "bcd\r\n"] {
            block_on(program.write(line.as_bytes().into())).expect("it reads");
        }
        program.end();
        assert_eq!(all(&program), ("abc\r\nbcd\r\n".into(), String::new(), 0));
        assert!(matches!(
            block_on(program.write(Arc::from([1]))),
            Err(Failure::Broken(_))
        ));
    }

    /// More than is kept: the program waits meanwhile, and nothing of it is lost.
    #[test]
    fn a_program_waits_for_the_code() {
        let line = "for /l %i in (1,1,30000) do @echo 0123456789012345678901234567890123456789012345678901234567890";
        let program = Program::start(prompt(line), None).expect("it starts");
        std::thread::sleep(Duration::from_millis(200));
        assert!(program.said.now().out.len() <= MOST_KEPT + PIECE);
        assert_eq!(all(&program).0.len(), 30_000 * 63);
    }

    /// What stays behind would hold the pipes open for as long as it likes.
    #[test]
    fn what_a_program_leaves_running_ends_after_it() {
        let began = Instant::now();
        let program = Program::start(prompt("start /b ping -n 60 127.0.0.1& echo done"), None).expect("it starts");
        let (out, _, code) = all(&program);
        assert!(out.contains("done") && code == 0, "{out}");
        assert!(began.elapsed() < Duration::from_secs(30), "{:?}", began.elapsed());
    }

    /// As an installer, which would leave half of something behind.
    #[test]
    fn a_program_that_goes_on_to_its_end_does_so_without_anybody() {
        let scratch = Scratch::new("program-to-end");
        let mut about = prompt("ping -n 3 127.0.0.1& echo done> done.txt");
        about.folder = scratch.path().to_owned();
        about.to_end = true;
        drop(Program::start(about, None).expect("it starts"));
        soon(|| scratch.path().join("done.txt").exists());

        // What it leaves running does too, and nobody waits for that.
        let mut about = prompt("start /b ping -n 5 127.0.0.1 > left.txt& echo done& exit 4");
        about.folder = scratch.path().to_owned();
        about.to_end = true;
        let program = Program::start(about, None).expect("it starts");
        let (out, _, code) = all(&program);
        assert!(out.contains("done") && code == 4, "{out}");
        drop(program);
        let left = scratch.path().join("left.txt");
        soon(|| fs::read(&left).is_ok_and(|said| said.split(|byte| *byte == b'\n').count() > 9));
    }

    /// Waits until `is_so`, which takes a few seconds.
    #[track_caller]
    fn soon(is_so: impl Fn() -> bool) {
        let began = Instant::now();
        while !is_so() {
            assert!(began.elapsed() < Duration::from_secs(60), "it never came to that");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_program_ends_when_nobody_wants_it() {
        let turns = Arc::new(Semaphore::new(1));
        let turn = block_on(turns.clone().acquire_owned()).ok();
        let program = Program::start(prompt("ping -n 60 127.0.0.1"), turn).expect("it starts");
        assert_eq!(turns.available_permits(), 0);
        drop(program);
        let again = block_on(spawn(async move {
            timeout(Duration::from_secs(20), turns.acquire_owned()).await.is_ok()
        }));
        assert_eq!(again, Ok(true), "it has ended, and gave its turn back");
    }

    #[test]
    fn only_what_the_manifest_names_is_run() {
        let permission = Permission {
            grants: vec![
                Grant::Run("cmd".into()),
                Grant::Run("no-such-program".into()),
                Grant::Read(glint_model::plugins::Read::Chosen),
            ],
            reason: "To test".into(),
        };
        let programs = Programs::new(&[permission]);
        // It is called as whoever looked for it first has written it.
        let cmd = programs.find("CMD").expect("Windows has it");
        let is_cmd = cmd.file_name().is_some_and(|name| name.eq_ignore_ascii_case("cmd.exe"));
        assert!(cmd.is_absolute() && is_cmd, "{}", cmd.display());
        assert!(matches!(programs.find("powershell"), Err(Failure::Refused(_))));
        assert_eq!(
            programs.find("no-such-program"),
            Err(Failure::Said("no-such-program isn't on this PC.".into()))
        );
        assert_eq!(
            (programs.has("cmd"), programs.has("no-such-program")),
            (Ok(true), Ok(false))
        );
        assert!(matches!(programs.has("powershell"), Err(Failure::Refused(_))));
    }
}
