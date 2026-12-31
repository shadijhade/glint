//! The processes that the code of plugins runs in: one for each plugin, from its first command until a while after its
//! last.
//!
//! The process can do nothing by itself. It is in a job that gives it so much memory and no processes of its own, and it
//! gets what it asks Glint for (`asks`), as far as the person agreed to that. How shut in the code is besides depends on
//! the [`Engine`], the program that runs it.

mod asks;

use super::agents::{self, Agents};
use super::begun::Begun;
use super::files::{Files, How};
use super::finds::Find;
use super::given::{Kind, Record};
use super::net::Net;
use super::pictures::{Drawn, Frame, Pictures, Wanted, drawn_once, in_turn};
use super::programs::Programs;
use super::stored::Stored;
use super::talk::{Answer, NoAnswer, Talk};
use super::wish::{AskedLook, Wish};
use super::{Error, Part};
use crate::host::async_runtime::{spawn, spawn_blocking};
use crate::host::ipc::Channel;
use crate::{named_thread, ordinary, said};
use glint_model::custom::Target;
use glint_model::english;
use glint_model::format::{format_count, format_number};
use glint_model::i18n::{self, Language};
use glint_model::plugins::ask::Item;
use glint_model::plugins::page::{Block, Page, Progress, What};
use glint_model::plugins::picture::{Picture, Written};
use glint_model::plugins::region::{calendar_called, hour_cycle_of};
use glint_model::plugins::value::Tone;
use glint_model::plugins::wire::{Failure, PROTOCOL, Press, Spot, Start};
use glint_model::plugins::{Grant, Permission, Version};
use glint_win::job_objects::Job;
use glint_win::locale::{Locale, Setting};
use glint_win::process::launch::{Child, Launch, Stream};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::time::{sleep, timeout};
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};

/// How much memory a process may take. Its engine leaves less of it to the code itself.
const MEMORY: usize = 1 << 30;

/// How long to wait for what a process said last, once it has ended.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// The most things that a function of a plugin's opens, puts on the clipboard or asks the person.
const MOST_OPENED: usize = 10;

/// The most searches below a folder that a plugin has under way.
const MOST_FINDS: usize = 16;

/// How long the functions of a closed page have to put right what they must. The code's side of the conversation gives
/// them up a little before that.
const TIDIES: Duration = Duration::from_secs(12);

/// How many bytes are kept of what a plugin logs, and how many of one line.
const MOST_LOGGED: usize = 256 << 10;
const LONGEST_LINE: u64 = 8 << 10;

/// The process of each plugin's code, or the last one there was, by the plugin's id. For all of Glint's windows together.
static PROCESSES: Mutex<BTreeMap<String, Arc<Process>>> = Mutex::new(BTreeMap::new());

/// The program that runs a plugin's code, with all it is started with.
#[derive(Debug, Clone)]
pub(super) struct Engine {
    pub(super) program: PathBuf,
    pub(super) arguments: Vec<OsString>,
    /// What it finds in its environment, which has nothing else of the person's.
    pub(super) environment: Vec<(OsString, OsString)>,
    pub(super) patience: Patience,
    /// The program itself, held open so that it stays as it was looked at until it has started, where that matters
    /// (`native`).
    pub(super) _held: Option<Arc<File>>,
}

impl Engine {
    /// What starts it, without a window.
    pub(super) fn launch(&self) -> Launch {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let known = ["TEMP", "TMP"].map(|name| std::env::var_os(name).map(|value| (name, value)));
        let own = [
            ("SystemRoot", windows.clone()),
            ("windir", windows.clone()),
            ("NO_COLOR", "1".into()),
        ];
        let own = own.into_iter().chain(known.into_iter().flatten());
        let env = own.map(|(name, value)| (name.into(), value));
        Launch {
            program: self.program.clone(),
            args: self.arguments.clone(),
            // The plugin's own folder couldn't be renamed or deleted while a process is in it.
            folder: Some(windows.into()),
            env: env
                .chain(self.environment.iter().cloned())
                .map(|(name, value)| (name, Some(value)))
                .collect(),
            is_env_bare: true,
            flags: CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0,
            ..Launch::default()
        }
    }
}

/// How long Glint waits for a process.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    /// Until it is ready for its first command.
    pub(super) start: Duration,
    /// Until it has stopped what nobody waits for any more.
    pub(super) stop: Duration,
    /// After its last command, for the next one.
    pub(super) rest: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(30),
            stop: Duration::from_secs(5),
            rest: Duration::from_secs(120),
        }
    }
}

/// The code of a plugin, and what it has of Glint.
#[derive(Debug)]
pub(super) struct Code {
    /// The plugin's id.
    pub(super) id: String,
    /// The files it is made of.
    pub(super) parts: Vec<Part>,
    /// What the person agreed to.
    pub(super) may: Vec<Permission>,
    /// Where Glint keeps its own things, which are none of the plugin's business.
    pub(super) own: Vec<PathBuf>,
    /// Where the plugin's own are kept.
    pub(super) kept: PathBuf,
    /// The folder for the thumbnails that it has drawn.
    pub(super) thumbnails: PathBuf,
    /// The file that says what the person gave the plugin while it ran.
    pub(super) given: PathBuf,
    /// What there is of it for the person's own agents.
    pub(super) agents: agents::About,
}

/// What of a plugin's code has a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// What the person chose in a menu or in the palette.
    Command,
    /// What a file looks like.
    Preview,
    /// Something of the plugin's own.
    Place,
}

impl Shows {
    /// What the code is asked for with that.
    const fn method(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Preview => "preview",
            Self::Place => "place",
        }
    }
}

/// What comes of a command that a plugin's code runs, a preview or a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Something changed on its page: [`Session::news`]. This isn't said again before that was asked for, so a plugin
    /// that shows more than anybody can look at piles up nothing.
    News,
    /// Its code has something to ask the person: [`Session::wish`].
    Wish,
    /// Its code asks something of the look: [`Session::look`].
    Look,
    /// Something to open.
    Open {
        /// Where it is.
        path: PathBuf,
        /// Whether it is a folder, for a tab. A file is for its program.
        is_folder: bool,
    },
    /// An item to show where it is.
    Reveal(PathBuf),
    /// A web address for the browser.
    Visit(String),
    /// A text for the clipboard.
    Copy(String),
    /// All thumbnails that the plugin has drawn may be others now.
    Renew,
    /// The command is done. Its page stays until somebody closes it.
    Done,
    /// It is over, with its page.
    Over(Result<(), Stopped>),
}

/// What the person has Glint do with a file or a folder that is on a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// It is opened.
    Open,
    /// It is shown where it is.
    Reveal,
}

/// What is new on the page of a command since it was last asked for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct News {
    /// What is on it now.
    pub page: Option<Page>,
    /// How far the command is, or what was pressed on its page.
    pub progress: Option<Progress>,
    /// Something to say for a moment, which is no part of the page.
    pub notice: Option<String>,
}

/// Why a command that a plugin's code runs, or what was pressed on its page, came to nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Stopped {
    /// For the reason that the plugin gives.
    #[error("{0}")]
    Said(String),
    /// There is a fault in its code, which this is about: words for who wrote it.
    #[error("{}", said(english!("There is a fault in the plugin: {error}"), &[("error", .0)]))]
    Broken(String),
    /// That, with where it is.
    #[error(
        "{}",
        said(
            english!("There is a fault in the plugin, in {file}, line {line}: {error}"),
            &[("file", &.0.file), ("line", &.0.line.to_string()), ("error", .1)]
        )
    )]
    BrokenAt(Spot, String),
    /// It wasn't ready in time.
    #[error("{}", said(english!("The plugin took too long to start."), &[]))]
    Slow,
    /// It was, and then gave no answer in time.
    #[error("{}", said(english!("The plugin took too long to answer."), &[]))]
    Late,
    /// Its process ended.
    #[error("{}", said(english!("The plugin stopped working."), &[]))]
    Ended,
    /// The code needed more memory than there is for it.
    #[error("{}", said(english!("The plugin ran out of memory."), &[]))]
    Full,
}

/// A command that a plugin's code runs, a preview or a place, and the page it shows. When this is dropped, both are over.
#[derive(Debug)]
pub struct Session {
    process: Arc<Process>,
    page: u64,
}

/// What a plugin's code does when something is chosen that it found. Its process stays for that as long as this does.
#[derive(Debug)]
pub struct Function {
    process: Arc<Process>,
    /// Which one it is.
    params: Json,
}

/// Something that a plugin's code is asked for and has no page. It is taken back when this is dropped.
#[derive(Debug)]
pub(super) struct Call {
    process: Arc<Process>,
    number: u64,
    method: &'static str,
    params: Json,
    is_answered: bool,
}

/// The process of a plugin's code.
#[derive(Debug)]
struct Process {
    /// The plugin's id.
    id: String,
    talk: Arc<Talk>,
    /// What it was told that Glint speaks.
    language: Language,
    /// The files the plugin was made of when it started.
    parts: Vec<Part>,
    files: Files,
    stored: Stored,
    /// The folder for the thumbnails that the code has drawn.
    thumbnails: PathBuf,
    given: Arc<Record>,
    finds: Begun<Find>,
    pictures: Pictures,
    programs: Programs,
    net: Arc<Net>,
    agents: Arc<Agents>,
    /// Whether it may have to do with the look.
    has_looks: bool,
    log: Arc<Mutex<Log>>,
    /// Hears, once all is in the log, whether that says that the memory ran out.
    last_words: Mutex<mpsc::Receiver<bool>>,
    child: Child,
    /// Ends the process with Glint, however that ends.
    _job: Job,
    patience: Patience,
    /// Has a permit once the code is ready for commands, and is closed when the process has ended.
    ready: Semaphore,
    /// Whether the code has done something that would be done twice if it began again.
    has_acted: AtomicBool,
    now: Mutex<Now>,
}

/// How things stand.
#[derive(Debug, Default)]
struct Now {
    stage: Stage,
    /// The pages that somebody has a [`Session`] of, by their numbers.
    pages: HashMap<u64, Running>,
    /// Those that nobody has any more, while their functions still put something right.
    closing: HashSet<u64>,
    /// The numbers of the calls that somebody waits for without a page.
    calls: HashSet<u64>,
    /// How many more were promised that this process has them.
    coming: usize,
    /// When there was nothing to do last, and whether somebody waits to end the process for that.
    free_since: Option<Instant>,
    is_watched: bool,
    /// Why the process ends, once it does.
    why: Option<Stopped>,
}

/// How far the life of a process is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Stage {
    /// It is there for all that the plugin does.
    #[default]
    Serving,
    /// Another one is, as the plugin's files have changed. This one ends with those it has.
    Old,
    /// Glint ends it.
    Ending,
    /// It has ended.
    Ended,
}

/// What a page begins with.
struct Begin {
    /// What the code is asked for, and with what besides the items.
    method: &'static str,
    params: Json,
    beginning: Beginning,
}

/// How it is with the function that a page began with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beginning {
    /// It is running, and the person waits for it.
    Awaited,
    /// It is running, and nobody asked for that: a preview comes with a look at a file.
    Unasked,
    /// It has ended.
    Over,
}

/// What has a page, and what goes on for it.
#[derive(Debug)]
struct Running {
    events: Channel<Event>,
    news: News,
    /// What its code asks the person, and what of the look.
    wishes: VecDeque<Wish>,
    looks: VecDeque<AskedLook>,
    /// Whether it came without anybody's asking for it.
    is_unasked: bool,
    has_page: bool,
    beginning: Beginning,
    /// The functions that are running of what was pressed on its page, by the numbers of their calls, with whether it was
    /// a press at all. The last one began last.
    pressed: Vec<(u64, bool)>,
    /// How much they opened and asked since the last of them began.
    opened: usize,
    /// How often the code asked an agent since the last press.
    asked: usize,
    is_over: bool,
}

/// What a plugin logs: the end of it.
#[derive(Debug, Default)]
struct Log {
    lines: VecDeque<String>,
    bytes: usize,
}

/// Has the plugin's `code` do what its `function` is there for, which `shows` a page, with the items at `targets`. What
/// comes of it goes to `events`, some of it before this answers. Whoever listens only passes it on: nothing may be asked
/// of the [`Session`] from there.
///
/// # Errors
///
/// When its process can't be started, or an item has a name that isn't text.
pub(super) fn open(
    engine: &Engine,
    code: Code,
    (shows, function): (Shows, &str),
    targets: &[Target],
    events: Channel<Event>,
) -> Result<Session, Error> {
    let process = process(engine, code).map_err(Error::Start)?;
    let begin = Begin {
        method: shows.method(),
        params: json!({ "name": function }),
        beginning: if shows == Shows::Preview {
            Beginning::Unasked
        } else {
            Beginning::Awaited
        },
    };
    process.open(begin, targets, events)
}

/// Asks the plugin's `code` for what `method` is, with the `params` that come of the items at `targets`, which the person
/// has in front of them.
///
/// # Errors
///
/// As [`open`].
pub(super) fn ask(
    engine: &Engine,
    code: Code,
    method: &'static str,
    targets: &[Target],
    params: impl FnOnce(Vec<Item>) -> Json,
) -> Result<Call, Error> {
    let process = process(engine, code).map_err(Error::Start)?;
    let (number, items) = process.begins(How::Shown, targets, |now, number| {
        now.calls.insert(number);
    })?;
    Ok(Call {
        process,
        number,
        method,
        params: params(items),
        is_answered: false,
    })
}

/// What the plugin called `id` has logged since Glint started, line by line.
#[must_use]
pub fn log(id: &str) -> Vec<String> {
    let process = PROCESSES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(id)
        .cloned();
    process.map_or_else(Vec::new, |process| process.log().lines.iter().cloned().collect())
}

/// Ends the process of the plugin called `id`, whose files are about to go, and whatever it does.
pub(super) fn end_all(id: &str) {
    let mut processes = PROCESSES.lock().unwrap_or_else(PoisonError::into_inner);
    let last = processes.remove(id);
    drop(processes);
    if let Some(last) = last {
        last.end(Some(Stopped::Ended));
    }
}

/// Ends the processes that do nothing now, and waits until they are gone.
pub(crate) fn end_idle() {
    let processes = PROCESSES.lock().unwrap_or_else(PoisonError::into_inner);
    let all: Vec<_> = processes.values().cloned().collect();
    drop(processes);
    for process in all {
        let is_idle = process.now().is_idle();
        if is_idle {
            process.end(Some(Stopped::Ended));
            let _ = process.child.wait();
        }
    }
}

/// The plugin called `id` doesn't have `one` any more, which the person gave it while it ran. That is written in the file
/// `given`.
///
/// # Errors
///
/// When Windows can't write that down.
pub(super) fn take_back(id: &str, given: PathBuf, kind: Kind, one: &str) -> Result<(), Failure> {
    let processes = PROCESSES.lock().unwrap_or_else(PoisonError::into_inner);
    let running = processes.get(id).cloned();
    drop(processes);
    match running {
        Some(process) => process.gives_back(kind, one),
        None => Record::at(given).remove(kind, one),
    }
}

/// The process that has `code`: the one there is, or a new one.
///
/// # Errors
///
/// When a new one can't be started.
fn process(engine: &Engine, code: Code) -> io::Result<Arc<Process>> {
    // Held until the new one is there, so that two calls at once don't start two.
    let mut processes = PROCESSES.lock().unwrap_or_else(PoisonError::into_inner);
    let last = processes.get(&code.id).cloned();
    if let Some(last) = last.as_ref().filter(|last| last.takes(&code.parts)) {
        return Ok(last.clone());
    }
    let id = code.id.clone();
    let log = last.as_ref().map(|last| last.log.clone()).unwrap_or_default();
    let new = Process::start(engine, code, log)?;
    processes.insert(id, new.clone());
    drop(processes);
    if let Some(last) = last {
        last.grow_old();
    }
    Ok(new)
}

impl Session {
    /// What is new on its page since this was last asked.
    #[must_use]
    pub fn news(&self) -> News {
        let mut now = self.process.now();
        let running = now.pages.get_mut(&self.page);
        running
            .map(|running| std::mem::take(&mut running.news))
            .unwrap_or_default()
    }

    /// The next thing that its code asks the person, if there is one that this didn't give yet.
    #[must_use]
    pub fn wish(&self) -> Option<Wish> {
        self.process
            .with(self.page, |running| running.wishes.pop_front())
            .flatten()
    }

    /// The next thing that its code asks of the look, if there is one that this didn't give yet.
    #[must_use]
    pub fn look(&self) -> Option<AskedLook> {
        self.process
            .with(self.page, |running| running.looks.pop_front())
            .flatten()
    }

    /// Stops the function that it began with, where that goes on once it has shown its page. The page stays:
    /// [`Event::Done`] comes.
    pub fn stop(&self) {
        self.process.talk.take_back(self.page);
    }

    /// Whether the plugin's code has done something that would be done twice if it all began again: wrote files, started a
    /// program, sent something, or did something in the window. That counts for all that this code does, on any page.
    #[must_use]
    pub fn has_acted(&self) -> bool {
        self.process.has_acted.load(Ordering::Relaxed)
    }

    /// What the person's agent is called that is at work for the page, if its code has asked one. The work is lost with the
    /// page.
    #[must_use]
    pub fn at_work(&self) -> Option<&'static str> {
        self.process.agents.at_work(self.page)
    }

    /// Tells its code whether the page `is_in_sight`: as long as it hears nothing of that, it is.
    pub fn comes_into_sight(&self, is_in_sight: bool) {
        let params = json!({ "page": self.page, "isInSight": is_in_sight });
        self.process.talk.tell("sight", params);
    }

    /// Has the code do what `press` says. The answer comes when that is done, or there is no page any more.
    ///
    /// # Errors
    ///
    /// Why it came to nothing.
    pub fn press(&self, press: Press) -> impl Future<Output = Result<(), Stopped>> + Send + 'static + use<> {
        let (process, page) = (self.process.clone(), self.page);
        async move { process.press(page, press, &[]).await }
    }

    /// Runs the function that `press` names with the items at `paths`, which were dropped on the page. They are the
    /// code's as long as those are that were chosen for it.
    ///
    /// # Errors
    ///
    /// As those of [`press`](Self::press), or when an item has a name that isn't text.
    pub fn drop_on(
        &self,
        press: Press,
        paths: Vec<PathBuf>,
    ) -> impl Future<Output = Result<(), Stopped>> + Send + 'static + use<> {
        let (process, page) = (self.process.clone(), self.page);
        async move {
            let this = process.clone();
            let given = spawn_blocking(move || this.files.give_more(page, paths)).await;
            match given {
                Ok(Ok(items)) => process.press(page, press, &items).await,
                Ok(Err(error)) => Err(Stopped::Said(error.to_string())),
                Err(_) => Ok(()),
            }
        }
    }

    /// Whether its code has a right to what is at `path`, which it says is on its page. Nothing else there is opened or
    /// shown for the person: only the code says that it is what they see.
    #[must_use]
    pub fn reaches(&self, path: &str) -> bool {
        self.process.files.reaches(path)
    }

    /// Finds the item at `path` on its page, for this to be done with it: the path that it has, and whether it is a folder.
    ///
    /// # Errors
    ///
    /// When it isn't there any more, its code has [no right](Self::reaches) to it, or to open it is to run it.
    pub fn item(
        &self,
        path: String,
        act: Act,
    ) -> impl Future<Output = Result<(PathBuf, bool), Stopped>> + Send + 'static + use<> {
        let process = self.process.clone();
        async move {
            let this = process.clone();
            let found = spawn_blocking(move || match act {
                Act::Open => this.files.to_open(&path),
                Act::Reveal => this.files.to_show(&path).map(|(path, item)| (path, item.is_folder)),
            });
            let found = found.await.map_err(|_| Stopped::Ended)?;
            found.map_err(|failure| process.why(failure).unwrap_or(Stopped::Ended))
        }
    }

    /// A `picture` that is on its page, as it is seen in its `frame`. `None` when it can't be made, which the plugin's log
    /// says. Whoever doesn't need it any more drops this, and nothing more is done for it.
    pub fn draw(&self, picture: Picture, frame: Frame) -> impl Future<Output = Option<Drawn>> + Send + 'static + use<> {
        self.process
            .clone()
            .draws(move |process, wanted| process.pictures.drawn(&process.files, &picture, frame, wanted))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let (process, page) = (self.process.clone(), self.page);
        // Files that were begun are deleted with it, and whoever closes a page doesn't wait for that.
        drop(spawn_blocking(move || process.close(page)));
    }
}

impl Call {
    /// The code's answer, when it has one within its `patience`: nobody sees that something is under way here. It has one
    /// for once.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub(super) async fn answer(&mut self, patience: Duration) -> Result<Json, Stopped> {
        self.answer_with_bytes(patience).await.map(|(answer, _)| answer)
    }

    /// As [`answer`](Self::answer), with the bytes that come with it.
    ///
    /// # Errors
    ///
    /// As [`answer`](Self::answer).
    pub(super) async fn answer_with_bytes(&mut self, patience: Duration) -> Result<Answer, Stopped> {
        let (process, params) = (self.process.clone(), std::mem::take(&mut self.params));
        // To start takes its time, and isn't the code's fault.
        if process.ready.acquire().await.is_err() {
            return Err(process.ending());
        }
        let answer = timeout(patience, process.talk.call(self.number, self.method, params)).await;
        self.is_answered = answer.is_ok();
        match answer {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(NoAnswer::Failed(why))) => Err(process.why(why).unwrap_or(Stopped::Ended)),
            Ok(Err(NoAnswer::Ended)) => Err(process.ending()),
            Err(_) => {
                process.note(&format!("no answer to \"{}\" within {patience:?}", self.method));
                Err(Stopped::Late)
            }
        }
    }

    /// The picture that is in the code's `answer`, as it is seen in its `frame`. `None` when there is none in it, or it can't
    /// be made, which the plugin's log says.
    ///
    /// # Errors
    ///
    /// When what is in it is no picture.
    pub(super) async fn draw(&self, (answer, bytes): Answer, frame: Frame) -> Result<Option<Drawn>, Stopped> {
        let written = serde_json::from_value::<Option<Written>>(answer).map_err(|error| error.to_string());
        let read = written.and_then(|written| written.map(|written| written.read(&bytes)).transpose());
        let picture = read.map_err(|wrong| {
            self.process.note(&wrong);
            Stopped::Broken(wrong)
        })?;
        let Some(picture) = picture else {
            return Ok(None);
        };
        let process = self.process.clone();
        Ok(process
            .draws(move |process, wanted| drawn_once(&process.files, &picture, frame, wanted))
            .await)
    }
}

impl Call {
    /// Whether the code may have looked at more for this than at the items that it is about.
    pub(super) fn has_looked_beside(&self) -> bool {
        self.process.files.has_looked_beside(self.number)
    }

    /// What the code wants opened when the person chooses something: the item at `path`, and whether it is a folder. `None`
    /// when it may not have that opened, which its log says.
    pub(super) fn opens(&self, path: &str) -> Option<(PathBuf, bool)> {
        let opened = self.process.files.to_open(path);
        opened.inspect_err(|why| self.process.note(&why.to_string())).ok()
    }

    /// The function of what the code has found, as this search, in the place `at` of its answer.
    pub(super) fn function(&self, at: usize) -> Function {
        self.process.now().coming += 1;
        Function {
            process: self.process.clone(),
            params: json!({ "search": self.number, "at": at }),
        }
    }
}

impl Function {
    /// Has the code do it, as [`open`](super::open) does with a command. That its process has ended meanwhile comes as an
    /// event.
    ///
    /// # Errors
    ///
    /// As [`open`](super::open).
    pub fn open(&self, events: Channel<Event>) -> Result<Session, Error> {
        self.process.now().coming += 1;
        let begin = Begin {
            method: "found",
            params: self.params.clone(),
            beginning: Beginning::Awaited,
        };
        self.process.clone().open(begin, &[], events)
    }
}

impl Drop for Function {
    fn drop(&mut self) {
        self.process.now().coming -= 1;
        self.process.rest();
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let (process, number, is_answered) = (self.process.clone(), self.number, self.is_answered);
        drop(spawn_blocking(move || {
            process.now().calls.remove(&number);
            process.over(number);
            if !is_answered {
                drop(spawn(process.stop()));
            }
        }));
    }
}

/// What the code has to know of a Glint that speaks `language`, and of this PC.
fn start(language: Language) -> Start {
    let set = |setting| Locale::default().setting(setting).unwrap_or_default();
    let name = set(Setting::Name);
    // Windows can say with it how text is sorted, as in `de-DE_phoneb`.
    let name = name.split('_').next().filter(|name| !name.is_empty());
    let mark_of = |number: String| number.replace(|c: char| c.is_ascii_digit(), "");
    Start {
        protocol: PROTOCOL,
        glint: Version::of_glint().to_string(),
        language: language.code().to_owned(),
        is_right_to_left: i18n::is_rtl(language),
        region: name.unwrap_or("en-US").to_owned(),
        calendar: calendar_called(&set(Setting::Calendar)),
        hour_cycle: hour_cycle_of(&set(Setting::TimePicture)),
        decimal: mark_of(format_number(0.5)),
        group: mark_of(format_count(1_000)),
    }
}

impl Process {
    /// Starts a process for `code`, which goes on with the `log` of the last one.
    ///
    /// # Errors
    ///
    /// When Windows can't start it, or can't hold it to its limits.
    fn start(engine: &Engine, code: Code, log: Arc<Mutex<Log>>) -> io::Result<Arc<Self>> {
        let started = ordinary::start(Launch {
            input: Stream::Pipe,
            output: Stream::Pipe,
            errors: Stream::Pipe,
            ..engine.launch()
        })?;
        let child = started.child;
        let held = Job::limited(MEMORY).and_then(|job| job.assign(&child).map(|()| job));
        let pipes = (started.input, started.output, started.errors);
        let (Ok(job), (Some(stdin), Some(stdout), Some(stderr))) = (held, pipes) else {
            let _ = child.kill();
            return Err(io::Error::other("the process couldn't be held to its limits"));
        };
        let given = Arc::new(Record::at(code.given));
        let (tell, last_words) = mpsc::channel();
        let now = Now {
            coming: 1,
            ..Now::default()
        };
        let talk = Talk::to(stdin);
        let process = Arc::new(Self {
            agents: Agents::new(&code.id, &code.may, code.agents, talk.clone()),
            talk,
            language: i18n::current(),
            files: Files::new(&code.may, &code.own, given.picked()),
            stored: Stored::new(code.kept),
            thumbnails: code.thumbnails,
            finds: Begun::new("search", MOST_FINDS),
            pictures: Pictures::new(),
            programs: Programs::new(&code.may),
            net: Arc::new(Net::new(&code.may, given.clone())),
            has_looks: code.may.iter().any(|entry| entry.grants.contains(&Grant::Looks)),
            given,
            id: code.id,
            parts: code.parts,
            log: log.clone(),
            last_words: Mutex::new(last_words),
            child,
            _job: job,
            patience: engine.patience,
            ready: Semaphore::new(0),
            has_acted: AtomicBool::new(false),
            now: Mutex::new(now),
        });
        named_thread("plugin-log", move || {
            let mut from = BufReader::new(stderr);
            let mut line = Vec::new();
            let mut ran_full = false;
            while from
                .by_ref()
                .take(LONGEST_LINE)
                .read_until(b'\n', &mut line)
                .is_ok_and(|read| read > 0)
            {
                let said = String::from_utf8_lossy(line.trim_ascii_end()).into_owned();
                line.clear();
                ran_full |= says_full(&said);
                log.lock().unwrap_or_else(PoisonError::into_inner).add(said);
            }
            // Nobody may be there any more.
            let _ = tell.send(ran_full);
        });
        process.talk.hear(stdout, process.clone());
        process.begin();
        Ok(process)
    }

    /// Tells the code what it has to know, before anything else. What it is asked for meanwhile waits in the pipe.
    fn begin(self: &Arc<Self>) {
        let begun = self.talk.call(self.talk.number(), "start", json!(start(self.language)));
        let this = self.clone();
        drop(spawn(async move {
            let why = match timeout(this.patience.start, begun).await {
                Ok(Ok(_)) => return this.ready.add_permits(1),
                // Whoever reads tells of its end.
                Ok(Err(NoAnswer::Ended)) => return,
                Ok(Err(NoAnswer::Failed(why))) => this.why(why),
                Err(_) => Some(Stopped::Slow),
            };
            this.end(why);
        }));
    }

    /// Whether this process is the one for the next call of a plugin that is made of these `parts`, in the language spoken
    /// now. If so, it stays for that, which has to [begin](Self::begins) here.
    fn takes(&self, parts: &[Part]) -> bool {
        let mut now = self.now();
        let is_it = now.stage == Stage::Serving && self.parts == parts && self.language == i18n::current();
        now.coming += usize::from(is_it);
        is_it
    }

    /// Another process has the plugin's calls from now on.
    fn grow_old(self: &Arc<Self>) {
        let mut now = self.now();
        if now.stage == Stage::Serving {
            now.stage = Stage::Old;
        }
        drop(now);
        self.rest();
    }

    /// Begins a call that this process was [taken](Self::takes) for: hands over the items at `targets`, and has `notes`
    /// write down its number.
    ///
    /// # Errors
    ///
    /// When one of the items has a name that isn't text.
    fn begins(
        self: &Arc<Self>,
        how: How,
        targets: &[Target],
        notes: impl FnOnce(&mut Now, u64),
    ) -> Result<(u64, Vec<Item>), Error> {
        let number = self.talk.number();
        let items = self.files.give(number, how, targets);
        let mut now = self.now();
        now.coming -= 1;
        if items.is_ok() {
            notes(&mut now, number);
        }
        drop(now);
        if items.is_err() {
            self.rest();
        }
        Ok((number, items?))
    }

    /// Has the code do what a page is to `begin` with.
    ///
    /// # Errors
    ///
    /// When one of the items at `targets` has a name that isn't text.
    fn open(self: Arc<Self>, begin: Begin, targets: &[Target], events: Channel<Event>) -> Result<Session, Error> {
        let Begin {
            method,
            params,
            beginning,
        } = begin;
        let running = Running {
            events,
            news: News::default(),
            wishes: VecDeque::new(),
            looks: VecDeque::new(),
            is_unasked: beginning == Beginning::Unasked,
            has_page: false,
            beginning,
            pressed: Vec::new(),
            opened: 0,
            asked: 0,
            is_over: false,
        };
        let (page, items) = self.begins(How::Chosen, targets, |now, page| {
            now.pages.insert(page, running);
        })?;
        // Asked before anybody has the page, who could close it.
        let answer = self.talk.call(page, method, and(params, "items", json!(items)));
        let process = self.clone();
        drop(spawn(async move {
            let answer = answer.await;
            // Code that couldn't start may answer all the same, and that means nothing.
            let is_ready = process.ready.acquire().await.is_ok();
            process.answered(page, if is_ready { answer } else { Err(NoAnswer::Ended) });
        }));
        Ok(Session { process: self, page })
    }

    /// The function that the page `page` is there for has ended.
    fn answered(&self, page: u64, answer: Result<Answer, NoAnswer>) {
        let how = match answer {
            Ok((shown, bytes)) => {
                if !shown.is_null() {
                    self.show(page, 0, shown, bytes);
                }
                Ok(())
            }
            Err(NoAnswer::Failed(why)) => self.why(why).map_or(Ok(()), Err),
            Err(NoAnswer::Ended) => Err(self.ending()),
        };
        self.with(page, |running| {
            running.beginning = Beginning::Over;
            if how.is_ok() && running.has_page {
                let _ = running.events.send(Event::Done);
            } else {
                running.is_over = true;
                let _ = running.events.send(Event::Over(how));
            }
        });
        if !self.has_page(page) {
            self.agents.closes(page);
        }
    }

    /// Has the code do what `press` says on the page `page`.
    ///
    /// # Errors
    ///
    /// Why it came to nothing. That the page is gone is no reason.
    async fn press(&self, page: u64, press: Press, dropped: &[Item]) -> Result<(), Stopped> {
        let mut params = and(json!(press), "page", page.into());
        if !dropped.is_empty() {
            params = and(params, "items", json!(dropped));
        }
        let number = self.talk.number();
        let begun = self.with(page, |running| {
            running.pressed.push((number, !press.in_passing));
            running.opened = 0;
            if !press.in_passing {
                running.asked = 0;
            }
        });
        if begun.is_none() {
            return Ok(());
        }
        let mut pressed = Pressed {
            process: self,
            page,
            number,
            is_answered: false,
        };
        let answer = self.talk.call(number, "press", params).await;
        pressed.is_answered = answer.is_ok();
        drop(pressed);
        match answer {
            Ok(_) => Ok(()),
            Err(NoAnswer::Failed(why)) => self.why(why).map_or(Ok(()), Err),
            Err(NoAnswer::Ended) => Err(self.ending()),
        }
    }

    /// Puts what the code has `shown` on the page `page`, as its state `version`.
    fn show(&self, page: u64, version: u64, shown: Json, bytes: Arc<[u8]>) {
        let read = Page::read(shown, bytes).map_err(|wrong| wrong.to_string());
        // What the look is made with changes it under the person's hand, as the code's own asks would.
        let read = read.and_then(|shown| {
            if shown.makes_looks() && !self.has_looks {
                Err("nothing in \"may\" lets the plugin have to do with the `looks` of Glint".to_owned())
            } else {
                Ok(shown)
            }
        });
        let mut shown = read.unwrap_or_else(|wrong| {
            self.note(&wrong);
            let fault = Block {
                id: String::new(),
                what: What::Note(Tone::Bad, Stopped::Broken(wrong).to_string()),
            };
            Page {
                blocks: vec![fault],
                ..Page::default()
            }
        });
        shown.version = version;
        self.with(page, |running| {
            running.has_page = true;
            running.tell(|news| news.page = Some(shown));
        });
    }

    /// Has `act` do something in the window of the page `page`. That is only for a function that the person waits for: a
    /// plugin has nothing to open and nothing to ask by itself. A preview comes with a look at a file, so its own function
    /// is none of those, and what was pressed on it is.
    ///
    /// # Errors
    ///
    /// When there is none, or this is too much.
    fn in_window(&self, page: u64, act: impl FnOnce(&mut Running)) -> Result<(), Failure> {
        let done = self.with(page, |running| {
            running.opened += 1;
            let is_waited_for = !running.pressed.is_empty() || running.beginning == Beginning::Awaited;
            (is_waited_for && running.opened <= MOST_OPENED).then(|| act(running))
        });
        done.flatten().ok_or_else(|| {
            Failure::Refused(format!(
                "that is for a function that somebody waits for, as after a press on a button, and {MOST_OPENED} times at \
                 most"
            ))
        })
    }

    /// The press for whose function an agent is asked on the page `page`. As that costs the person something, it has to be
    /// one: no page asks an agent as it is shown, or while they write in a field.
    ///
    /// # Errors
    ///
    /// When there is none, or this is too much.
    fn pressed_for_agent(&self, page: u64) -> Result<u64, Failure> {
        let press = self.with(page, |running| {
            running.asked += 1;
            let mut pressed = running.pressed.iter().rev();
            let (press, _) = pressed.find(|(_, is_one)| *is_one)?;
            (running.asked <= MOST_OPENED).then_some(*press)
        });
        press.flatten().ok_or_else(|| {
            Failure::Refused(format!(
                "that is for a function after a press on a button, and {MOST_OPENED} times at most"
            ))
        })
    }

    /// Whether the page `page` is there and not over.
    fn has_page(&self, page: u64) -> bool {
        self.with(page, |_| ()).is_some()
    }

    /// What `act` makes of what goes on for the page `page`, unless that is over.
    fn with<T>(&self, page: u64, act: impl FnOnce(&mut Running) -> T) -> Option<T> {
        let mut now = self.now();
        let running = now.pages.get_mut(&page).filter(|running| !running.is_over);
        running.map(act)
    }

    /// Nobody has the page `page` any more. Its functions are stopped, and what they have begun goes once they have put
    /// right what they must.
    fn close(self: &Arc<Self>, page: u64) {
        let mut now = self.now();
        now.pages.remove(&page);
        now.closing.insert(page);
        drop(now);
        self.agents.closes(page);
        self.talk.take_back(page);
        let this = self.clone();
        drop(spawn(async move {
            let closed = this.talk.call(this.talk.number(), "closed", json!({ "page": page }));
            // Whatever comes of that, or doesn't.
            let _ = timeout(TIDIES, closed).await;
            // Files are deleted with it.
            drop(spawn_blocking(move || {
                this.now().closing.remove(&page);
                this.over(page);
            }));
        }));
        drop(spawn(self.clone().stop()));
    }

    /// The call `call` is over, and nobody waits for it any more: so is all that the code began for it.
    fn over(self: &Arc<Self>, call: u64) {
        let is_last = self.now().is_idle();
        self.finds.over(call, is_last);
        self.pictures.rests.over(call, is_last);
        self.programs.begun.over(call, is_last);
        self.net.begun.over(call, is_last);
        // After the programs, which may have some of them open.
        self.files.over(call);
        self.rest();
    }

    /// What `makes` makes of a picture of the code's, while somebody waits for that. `None` when it can't, which the log says.
    /// Whoever doesn't need it any more drops this, and nothing more is done for it.
    async fn draws(
        self: Arc<Self>,
        makes: impl FnOnce(&Self, Wanted) -> Result<Drawn, Failure> + Send + 'static,
    ) -> Option<Drawn> {
        // This is there as long as somebody waits.
        let waits = Arc::new(());
        let waiting = Arc::downgrade(&waits);
        let this = self.clone();
        let drawn = in_turn(move || makes(&this, &|| waiting.strong_count() > 0)).await;
        drawn.inspect_err(|why| self.note(&why.to_string())).ok()
    }

    /// Goes on with `it`, which is among `begun` then, for the call `owner` of the code's or for all of them. Gives its
    /// number.
    ///
    /// # Errors
    ///
    /// When there is too much of this already, or the call is over.
    fn keeps<T>(&self, begun: &Begun<T>, owner: Option<u64>, it: T) -> Result<u64, Failure> {
        let number = begun.add(owner, it)?;
        // Whoever ended the call meanwhile didn't find this.
        if self.now().is_under_way(owner) {
            Ok(number)
        } else {
            begun.end(number);
            Err(Failure::Cancelled)
        }
    }

    /// The person takes back `one` that they gave the plugin.
    ///
    /// # Errors
    ///
    /// When Windows can't write that down.
    fn gives_back(&self, kind: Kind, one: &str) -> Result<(), Failure> {
        self.given.remove(kind, one)?;
        if matches!(kind, Kind::Folder | Kind::File) {
            self.files.pick(self.given.picked());
        }
        Ok(())
    }

    /// Looks whether the code has stopped what it was told to: while it calculates, it hears nothing.
    async fn stop(self: Arc<Self>) {
        let answer = self.talk.call(self.talk.number(), "ping", Json::Null);
        if timeout(self.patience.stop, answer).await.is_err() && self.now().is_free() {
            self.end(None);
        }
    }

    /// Ends the process when there is nothing left to do: an old one at once, any other after a while.
    fn rest(self: &Arc<Self>) {
        let mut now = self.now();
        if !now.is_idle() {
            return;
        }
        match now.stage {
            Stage::Old => {
                drop(now);
                self.end(None);
            }
            Stage::Serving => {
                now.free_since = Some(Instant::now());
                if !std::mem::replace(&mut now.is_watched, true) {
                    drop(now);
                    drop(spawn(Self::watch(Arc::downgrade(self), self.patience.rest)));
                }
            }
            Stage::Ending | Stage::Ended => {}
        }
    }

    /// Waits until `process` has had nothing to do for the time of its `rest`, and ends it. When something comes
    /// meanwhile, somebody else waits after that.
    async fn watch(process: Weak<Self>, rest: Duration) {
        let mut left = rest;
        loop {
            sleep(left).await;
            let Some(process) = process.upgrade() else {
                return;
            };
            let mut now = process.now();
            if !now.is_idle() || now.stage != Stage::Serving {
                now.is_watched = false;
                return;
            }
            left = rest.saturating_sub(now.free_since.map_or(rest, |since| since.elapsed()));
            if left.is_zero() {
                // In one go with looking: the next call is for another process.
                now.stage = Stage::Ending;
                drop(now);
                return process.end(None);
            }
        }
    }

    /// Ends the process, for the reason `why`.
    fn end(&self, why: Option<Stopped>) {
        let mut now = self.now();
        if now.stage != Stage::Ended {
            now.stage = Stage::Ending;
            now.why = now.why.take().or(why);
        }
        drop(now);
        // It can have ended by itself meanwhile.
        let _ = self.child.kill();
    }

    /// Whether the process, which has ended, said with its last words that its memory ran out.
    fn ran_full(&self) -> bool {
        let last_words = self.last_words.lock().unwrap_or_else(PoisonError::into_inner);
        last_words.recv_timeout(LAST_WORDS).unwrap_or_default()
    }

    /// Why the process ends, for whoever waited for its code.
    fn ending(&self) -> Stopped {
        self.now().why.clone().unwrap_or(Stopped::Ended)
    }

    /// Why something came to nothing, as whoever waits for it hears that. `None` when nobody does.
    fn why(&self, failure: Failure) -> Option<Stopped> {
        if matches!(
            failure,
            Failure::Refused(_) | Failure::Broken(_) | Failure::BrokenAt(..)
        ) {
            self.note(&failure.to_string());
        }
        match failure {
            Failure::Said(why) => Some(Stopped::Said(why)),
            Failure::Cancelled => None,
            Failure::Full => Some(Stopped::Full),
            Failure::Refused(why) | Failure::Broken(why) => Some(Stopped::Broken(why)),
            Failure::BrokenAt(spot, why) => Some(Stopped::BrokenAt(spot, why)),
        }
    }

    /// Adds a line of Glint's own to what the plugin logs.
    fn note(&self, line: &str) {
        self.log().add(format!("Glint: {line}"));
    }

    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether `line` is what an engine says when it gives up for want of memory: "FATAL ERROR: Reached heap limit Allocation
/// failed - JavaScript heap out of memory".
fn says_full(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    line.contains("fatal") && line.contains("out of memory")
}

impl Now {
    /// Whether nobody waits for anything here or looks at a page.
    fn is_free(&self) -> bool {
        self.pages.is_empty() && self.calls.is_empty() && self.coming == 0
    }

    /// Whether nothing goes on here either that nobody waits for.
    fn is_idle(&self) -> bool {
        self.is_free() && self.closing.is_empty()
    }

    /// Whether the call `call` isn't over yet, or any at all.
    fn is_under_way(&self, call: Option<u64>) -> bool {
        match call {
            Some(call) => self.pages.contains_key(&call) || self.calls.contains(&call) || self.closing.contains(&call),
            None => !(self.pages.is_empty() && self.calls.is_empty() && self.closing.is_empty()),
        }
    }
}

impl Running {
    /// Puts something among the news, and says so when there was none.
    fn tell(&mut self, tell: impl FnOnce(&mut News)) {
        let had_none = self.news == News::default();
        tell(&mut self.news);
        if had_none {
            let _ = self.events.send(Event::News);
        }
    }

    /// Asks the person for something.
    fn wishes(&mut self, wish: Wish) {
        self.wishes.push_back(wish);
        let _ = self.events.send(Event::Wish);
    }

    /// Asks something of the look.
    fn looks(&mut self, asked: AskedLook) {
        self.looks.push_back(asked);
        let _ = self.events.send(Event::Look);
    }
}

/// A function of a page's button while it is running.
struct Pressed<'a> {
    process: &'a Process,
    page: u64,
    /// The number of its call.
    number: u64,
    /// Whether it has ended well. Otherwise nobody hears any more what an agent does that it has asked.
    is_answered: bool,
}

impl Drop for Pressed<'_> {
    fn drop(&mut self) {
        let Self { process, number, .. } = *self;
        process.with(self.page, |running| {
            running.pressed.retain(|(press, _)| *press != number);
        });
        if !self.is_answered {
            process.agents.is_over(number);
        }
    }
}

/// `params` with one more among them.
fn and(mut params: Json, key: &str, value: Json) -> Json {
    if let Some(params) = params.as_object_mut() {
        params.insert(key.to_owned(), value);
    }
    params
}

impl Log {
    fn add(&mut self, line: String) {
        self.bytes += line.len();
        self.lines.push_back(line);
        while self.bytes > MOST_LOGGED {
            let first = self.lines.pop_front().unwrap_or_default();
            self.bytes -= first.len();
        }
    }
}

#[cfg(test)]
mod tests;
