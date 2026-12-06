//! The app's end of the pipe: whether the service is there (and really is the service), asking it
//! things, and turning it on or off, which runs the service executable elevated behind the UAC prompt.

use crate::install::StepError;
use crate::num;
use crate::pipe::PipeIo;
use crate::proto::{
    self, FRAME_GROWTH, FRAME_HITS, FRAME_JSON, FRAME_USAGE, HistoryAnswer, HistoryRequest, Hit, MAX_FRAME, Message,
    Request, SearchRequest, Sizes, Status, UsageMap, UsageRequest,
};
use crate::win::{self, Handle, os_error, wide};
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY, HWND,
    WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{FILE_SHARE_NONE, SECURITY_IDENTIFICATION};
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS,
};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, GetExitCodeProcess, INFINITE, OpenThread, THREAD_TERMINATE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::PCWSTR;

const SYSTEM: &str = "S-1-5-18";
const ADMINISTRATORS: &str = "S-1-5-32-544";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The service isn't running (or isn't installed).
    #[error("The instant search service isn't running")]
    NotRunning,
    /// It runs, but this user wasn't allowed to use it.
    #[error("Instant search was turned on for another user")]
    NoAccess,
    /// Something else answers on the pipe's name: never trusted.
    #[error("The instant search pipe is owned by {0}, not by the system: ignored")]
    Untrusted(String),
    /// The service answered with an error.
    #[error("{0}")]
    Service(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<proto::DecodeError> for Error {
    fn from(e: proto::DecodeError) -> Self {
        Error::Io(io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

/// Whether a pipe's owner can be the service: SYSTEM or administrators. A process running as a
/// user could create the pipe's name while the service is stopped, to feed the app made-up results.
pub(crate) fn trusted(owner: &str) -> bool {
    owner == SYSTEM || owner == ADMINISTRATORS
}

/// Opens the service's pipe, refusing any server it can't trust.
///
/// # Errors
///
/// `NotRunning` when neither the service's pipe nor its legacy one exists, `NoAccess` when this user may not open it,
/// `Untrusted` when the system doesn't own it, and `Io` when it can't be opened or its owner read, or when it stays
/// busy.
pub fn connect() -> Result<Handle, Error> {
    match connect_to(crate::PIPE_NAME, &trusted) {
        // A service from before 0.6, which can then be offered its update.
        Err(Error::NotRunning) => connect_to(crate::LEGACY_PIPE_NAME, &trusted),
        other => other,
    }
}

/// Opens the pipe `name`, if `trust` accepts the account that owns it.
///
/// # Errors
///
/// As `connect`, with `trust` deciding who may own the pipe.
pub(crate) fn connect_to(name: &str, trust: &dyn Fn(&str) -> bool) -> Result<Handle, Error> {
    for _ in 0..4 {
        // Identification only: the service can see who's asking, never act as them.
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_NONE.0)
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(name);
        let error = match opened {
            Ok(pipe) => {
                let handle = Handle::from(pipe);
                let owner = win::owner_of(handle.0).map_err(Error::Io)?;
                if !trust(&owner) {
                    return Err(Error::Untrusted(owner));
                }
                return Ok(handle);
            }
            Err(e) => e,
        };
        match error.raw_os_error().map(|code| WIN32_ERROR(code.cast_unsigned())) {
            Some(ERROR_PIPE_BUSY) => {
                let name = wide(name);
                // SAFETY: `name` ends in a NUL and outlives the call.
                let _ = unsafe { WaitNamedPipeW(PCWSTR(name.as_ptr()), 500) };
            }
            Some(ERROR_FILE_NOT_FOUND) => return Err(Error::NotRunning),
            Some(ERROR_ACCESS_DENIED) => return Err(Error::NoAccess),
            _ => return Err(Error::Io(error)),
        }
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::TimedOut,
        "the instant search service is busy",
    )))
}

const POOL_MAX: usize = 4;
const POOL_IDLE: Duration = Duration::from_secs(20);

struct PooledPipe {
    pipe: Handle,
    last_used: Instant,
}

static POOL: Mutex<Vec<PooledPipe>> = Mutex::new(Vec::new());

fn pool_take() -> Option<Handle> {
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    while let Some(entry) = pool.pop() {
        if entry.last_used.elapsed() < POOL_IDLE {
            return Some(entry.pipe);
        }
    }
    None
}

fn pool_put(pipe: Handle) {
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    pool.retain(|entry| now.saturating_duration_since(entry.last_used) < POOL_IDLE);
    if pool.len() < POOL_MAX {
        pool.push(PooledPipe { pipe, last_used: now });
    }
}

fn pool_clear() {
    POOL.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

/// Runs a framed read-only RPC on a pooled keepalive connection, transparently retrying once on a
/// fresh connection if a reused pipe was closed (idle timeout, service restart, or an older 1-shot
/// service that disconnects after each reply). Only a connection whose answer came whole (or as the service's error)
/// goes back to the pool: after any other error, a timeout too, it may be partway through one.
///
/// # Errors
///
/// Any error from connecting, and any from `f` on the fresh connection. An error from a reused pipe that isn't the
/// service's own is retried on a fresh connection first, unless the service stopped answering (`TimedOut`).
fn call_pooled<T>(mut f: impl FnMut(&Handle) -> Result<T, Error>) -> Result<T, Error> {
    if let Some(pipe) = pool_take() {
        match f(&pipe) {
            Ok(val) => {
                pool_put(pipe);
                return Ok(val);
            }
            Err(Error::Service(msg)) => {
                pool_put(pipe);
                return Err(Error::Service(msg));
            }
            // A hung service would only hang again, on a new connection.
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut => return Err(Error::Io(e)),
            Err(Error::Io(_) | Error::NotRunning) => {}
            Err(other) => return Err(other),
        }
    }
    let pipe = connect()?;
    match f(&pipe) {
        Ok(val) => {
            pool_put(pipe);
            Ok(val)
        }
        Err(Error::Service(msg)) => {
            pool_put(pipe);
            Err(Error::Service(msg))
        }
        Err(e) => Err(e),
    }
}

/// How long one read from the service, or one write to it (of up to `WRITE_STEP`), may wait before the app gives up
/// on it (`TimedOut`): a hung service would otherwise keep the asking thread for good, and one more with each status
/// poll. What it answers takes seconds at most, and a long answer comes a frame at a time. Listing shadow copies can
/// take longer while VSS starts; given up on, the app asks VSS itself when it runs as an administrator (`shadow::list`,
/// which waits as long as VSS takes), or else finds them by their devices (`shadow::probe`).
const STALL_LIMIT: Duration = Duration::from_secs(30);
/// The update hand-off's: before the service answers, it writes the new executable out, flushes it and starts it,
/// which an antivirus scanning the new file can hold up.
const UPDATE_STALL_LIMIT: Duration = Duration::from_secs(120);
/// How soon the watchdog cancels a call past its deadline again, in case its thread wasn't in it yet.
const CANCEL_AGAIN: Duration = Duration::from_millis(100);
/// The most a write sends at once, so a long one (the update's executable) gets a deadline per step.
const WRITE_STEP: usize = 64 << 10;

/// The threads in an exchange with the service, and when the call each one is in gives up. The watchdog (`watch`, a
/// thread started with the first exchange) cancels a call past its deadline. An entry, and the thread handle it owns,
/// goes only under the lock, so the watchdog never uses a closed handle; and a deadline is set only while its thread
/// is in that call, so nothing else the thread does is cancelled.
struct Waits {
    entries: Vec<Wait>,
    last_id: u64,
    /// When the watchdog wakes next; None while it has no deadline to wait for.
    wake: Option<Instant>,
    watching: bool,
}

struct Wait {
    id: u64,
    thread: Handle,
    deadline: Option<Instant>,
    /// The deadline passed during the call, which was cancelled.
    expired: bool,
}

static WAITS: Mutex<Waits> = Mutex::new(Waits {
    entries: Vec::new(),
    last_id: 0,
    wake: None,
    watching: false,
});
static WAITS_CHANGED: Condvar = Condvar::new();

#[cfg(test)]
thread_local! {
    /// The stall limit of this thread's exchanges, for a test: short, so that it takes a moment.
    static TEST_LIMIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

fn lock_waits() -> MutexGuard<'static, Waits> {
    WAITS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The watchdog's thread: cancels each call past its deadline, and again until its thread has left it.
fn watch() {
    let mut waits = lock_waits();
    loop {
        let now = Instant::now();
        let mut wake: Option<Instant> = None;
        for entry in &mut waits.entries {
            let Some(deadline) = entry.deadline else {
                continue;
            };
            let next = if deadline <= now {
                entry.expired = true;
                // SAFETY: the handle stays open while its entry is listed, and the lock held here keeps it listed.
                let _ = unsafe { CancelSynchronousIo(entry.thread.0) };
                now + CANCEL_AGAIN
            } else {
                deadline
            };
            wake = Some(wake.unwrap_or(next).min(next));
        }
        waits.wake = wake;
        waits = match wake {
            Some(at) => {
                WAITS_CHANGED
                    .wait_timeout(waits, at.saturating_duration_since(now))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => WAITS_CHANGED.wait(waits).unwrap_or_else(PoisonError::into_inner),
        };
    }
}

/// Sets the deadline of the entry `id`, or clears it (None); whether its last call expired.
fn set_deadline(id: u64, deadline: Option<Instant>) -> bool {
    let mut waits = lock_waits();
    let mut expired = false;
    if let Some(entry) = waits.entries.iter_mut().find(|entry| entry.id == id) {
        expired = std::mem::replace(&mut entry.expired, false);
        entry.deadline = deadline;
    }
    // The watchdog sleeps until the earliest deadline it knows of.
    if let Some(at) = deadline
        && waits.wake.is_none_or(|wake| at < wake)
    {
        WAITS_CHANGED.notify_one();
    }
    expired
}

/// `PipeIo` that gives up on a service that stops answering: a read or write left waiting for it longer than `limit`
/// is cancelled by the watchdog, and fails with `TimedOut`. Each call has a deadline of its own, so an answer that
/// keeps coming is never cut off, however long it takes in all. Used only on the thread that made it, whose calls the
/// watchdog cancels.
struct Watched<'a> {
    io: PipeIo<'a>,
    limit: Duration,
    /// This thread's entry in `WAITS`; None without a watchdog or a handle to the thread (no deadline then).
    id: Option<u64>,
}

impl<'a> Watched<'a> {
    fn new(pipe: &'a Handle, limit: Duration) -> Self {
        #[cfg(test)]
        let limit = TEST_LIMIT.get().unwrap_or(limit);
        // SAFETY: the calls take no pointers: a handle to this thread is asked for.
        let thread = unsafe { OpenThread(THREAD_TERMINATE, false, GetCurrentThreadId()) };
        let id = thread.ok().map(Handle).and_then(|thread| {
            let mut waits = lock_waits();
            if !waits.watching {
                let spawned = std::thread::Builder::new().name("index-watchdog".into()).spawn(watch);
                waits.watching = spawned.is_ok();
            }
            if !waits.watching {
                return None;
            }
            waits.last_id += 1;
            let id = waits.last_id;
            waits.entries.push(Wait {
                id,
                thread,
                deadline: None,
                expired: false,
            });
            Some(id)
        });
        Watched {
            io: PipeIo(pipe),
            limit,
            id,
        }
    }

    /// `call` on the pipe, with this thread's deadline set while it runs.
    ///
    /// # Errors
    ///
    /// `TimedOut` when the watchdog cancelled the call, and any other error of `call`.
    fn call<T>(&mut self, call: impl FnOnce(&mut PipeIo<'a>) -> io::Result<T>) -> io::Result<T> {
        let Some(id) = self.id else {
            return call(&mut self.io);
        };
        set_deadline(id, Some(Instant::now() + self.limit));
        let result = call(&mut self.io);
        let expired = set_deadline(id, None);
        match result {
            Err(e) if expired && e.raw_os_error() == Some(ERROR_OPERATION_ABORTED.0.cast_signed()) => Err(
                io::Error::new(io::ErrorKind::TimedOut, "the instant search service stopped answering"),
            ),
            other => other,
        }
    }
}

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.call(|io| io.read(buf))
    }
}

impl Write for Watched<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let step = &buf[..buf.len().min(WRITE_STEP)];
        self.call(|io| io.write(step))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            // The thread's handle closes under the lock, so the watchdog never uses a closed one.
            lock_waits().entries.retain(|entry| entry.id != id);
        }
    }
}

/// Sends `request` on the pipe.
///
/// # Errors
///
/// When the request can't be written to the pipe.
fn ask_ref(pipe: &Handle, request: &Request) -> Result<(), Error> {
    proto::write_request(&mut Watched::new(pipe, STALL_LIMIT), request).map_err(Error::Io)
}

/// Sends `request`, and hands the pipe back to wait for the answer.
///
/// # Errors
///
/// As `ask_ref`.
fn ask(pipe: Handle, request: &Request) -> Result<Handle, Error> {
    ask_ref(&pipe, request)?;
    Ok(pipe)
}

/// A reply frame as a message.
///
/// # Errors
///
/// `Io` when the frame isn't a JSON one or doesn't read as a message, and `Service` when the message is an error.
fn message(kind: u8, payload: &[u8]) -> Result<Message, Error> {
    if kind != FRAME_JSON {
        return Err(Error::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected frame",
        )));
    }
    match serde_json::from_slice(payload).map_err(|e| Error::Io(io::Error::new(io::ErrorKind::InvalidData, e)))? {
        Message::Error { message } => Err(Error::Service(message)),
        message => Ok(message),
    }
}

/// The next message on the pipe.
///
/// # Errors
///
/// `NotRunning` when the pipe is closed before a frame comes, and the errors of `message` and of reading the frame.
fn reply(pipe: &Handle) -> Result<Message, Error> {
    let (kind, payload) = proto::read_frame(&mut Watched::new(pipe, STALL_LIMIT), MAX_FRAME)
        .map_err(Error::Io)?
        .ok_or(Error::NotRunning)?;
    message(kind, &payload)
}

fn unexpected() -> Error {
    Error::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        "unexpected answer from the instant search service",
    ))
}

/// The service's status.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn status() -> Result<Status, Error> {
    call_pooled(status_ref)
}

/// The service's status, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn status_ref(pipe: &Handle) -> Result<Status, Error> {
    ask_ref(pipe, &Request::Status)?;
    match reply(pipe)? {
        Message::Status(status) => Ok(status),
        _ => Err(unexpected()),
    }
}

/// `status_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
#[cfg(test)]
pub(crate) fn status_on(pipe: Handle) -> Result<Status, Error> {
    let answer = status_ref(&pipe);
    drop(pipe);
    answer
}

/// Says this copy of Glint, not the Microsoft Store's, uses the service, so it stays when the Store's
/// copy that installed it goes; answers the status, as `status` does. None from a service from before
/// it, which closes the pipe without a word (where `reply` would say it isn't running).
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn claim() -> Result<Option<Status>, Error> {
    let pipe = ask(connect()?, &Request::Claim)?;
    match proto::read_frame(&mut Watched::new(&pipe, STALL_LIMIT), MAX_FRAME).map_err(Error::Io)? {
        None => Ok(None),
        Some((kind, payload)) => match message(kind, &payload)? {
            Message::Status(status) => Ok(Some(status)),
            _ => Err(unexpected()),
        },
    }
}

/// The sizes of the folder `path` and of each folder in it.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn sizes(path: &str) -> Result<Sizes, Error> {
    call_pooled(|pipe| sizes_ref(pipe, path, false))
}

/// `sizes`, with how many files and folders are below the folder (`Sizes::files` and `folders`). A service
/// from before answers without them.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn sizes_counted(path: &str) -> Result<Sizes, Error> {
    call_pooled(|pipe| sizes_ref(pipe, path, true))
}

/// `sizes` (or `sizes_counted`), asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn sizes_ref(pipe: &Handle, path: &str, count: bool) -> Result<Sizes, Error> {
    ask_ref(
        pipe,
        &Request::Sizes {
            path: path.to_string(),
            count,
        },
    )?;
    match reply(pipe)? {
        Message::Sizes(sizes) => Ok(sizes),
        _ => Err(unexpected()),
    }
}

/// `sizes_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
#[cfg(test)]
pub(crate) fn sizes_on(pipe: Handle, path: &str, count: bool) -> Result<Sizes, Error> {
    let answer = sizes_ref(&pipe, path, count);
    drop(pipe);
    answer
}

/// A disk-usage map of a folder (see `UsageRequest`). An older service that doesn't know the request
/// closes the pipe without an answer: an error like any other. One from before growth leaves out
/// what items held at a mark.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn usage(request: &UsageRequest) -> Result<UsageMap, Error> {
    call_pooled(|pipe| usage_ref(pipe, request))
}

/// `usage`, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn usage_ref(pipe: &Handle, request: &UsageRequest) -> Result<UsageMap, Error> {
    ask_ref(pipe, &Request::Usage(request.clone()))?;
    let mut io = Watched::new(pipe, STALL_LIMIT);
    let (mut nodes, mut previous) = (None, None);
    while let Some((kind, payload)) = proto::read_frame(&mut io, MAX_FRAME).map_err(Error::Io)? {
        match kind {
            FRAME_USAGE => nodes = Some(proto::decode_usage(&payload)?),
            FRAME_GROWTH => previous = Some(proto::decode_growth(&payload)?),
            _ => {
                return match (message(kind, &payload)?, nodes) {
                    (Message::Usage(summary), Some(nodes)) => {
                        // Earlier sizes that don't line up with the map are no use.
                        let previous = previous.filter(|p: &Vec<u64>| p.len() == nodes.len());
                        Ok(UsageMap {
                            nodes,
                            previous,
                            summary,
                        })
                    }
                    _ => Err(unexpected()),
                };
            }
        }
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "the instant search service closed the connection",
    )))
}

/// `usage_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
#[cfg(test)]
pub(crate) fn usage_on(pipe: Handle, request: &UsageRequest) -> Result<UsageMap, Error> {
    let answer = usage_ref(&pipe, request);
    drop(pipe);
    answer
}

/// Everything right inside a folder, for one Windows keeps this user out of. An older service that
/// doesn't know the request closes the pipe without an answer: an error like any other.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn list(path: &str) -> Result<Vec<Hit>, Error> {
    call_pooled(|pipe| list_ref(pipe, path))
}

/// `list`, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn list_ref(pipe: &Handle, path: &str) -> Result<Vec<Hit>, Error> {
    ask_ref(pipe, &Request::List { path: path.to_string() })?;
    let mut io = Watched::new(pipe, STALL_LIMIT);
    let mut hits = Vec::new();
    while let Some((kind, payload)) = proto::read_frame(&mut io, MAX_FRAME).map_err(Error::Io)? {
        if kind == FRAME_HITS {
            hits.extend(proto::decode_hits(&payload)?);
            continue;
        }
        return match message(kind, &payload)? {
            Message::Done { .. } => Ok(hits),
            _ => Err(unexpected()),
        };
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "the instant search service closed the connection",
    )))
}

/// `list_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
#[cfg(test)]
pub(crate) fn list_on(pipe: Handle, path: &str) -> Result<Vec<Hit>, Error> {
    let answer = list_ref(&pipe, path);
    drop(pipe);
    answer
}

/// What was renamed, moved and deleted on the indexed drives (see `HistoryRequest`). An older service
/// that doesn't know the request closes the pipe without an answer: an Io error, `UnexpectedEof`.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn history(request: &HistoryRequest) -> Result<HistoryAnswer, Error> {
    call_pooled(|pipe| history_ref(pipe, request))
}

/// `history`, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn history_ref(pipe: &Handle, request: &HistoryRequest) -> Result<HistoryAnswer, Error> {
    match answer_ref(pipe, &Request::History(request.clone()))? {
        Message::History(answer) => Ok(answer),
        _ => Err(unexpected()),
    }
}

/// `history_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
#[cfg(test)]
pub(crate) fn history_on(pipe: Handle, request: &HistoryRequest) -> Result<HistoryAnswer, Error> {
    let answer = history_ref(&pipe, request);
    drop(pipe);
    answer
}

/// Every tag on the indexed drives with how many items have it, most used first. An older service closes
/// the pipe on it: an Io error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn tags() -> Result<Vec<(String, u64)>, Error> {
    call_pooled(|pipe| match answer_ref(pipe, &Request::Tags)? {
        Message::Tags { tags } => Ok(tags),
        _ => Err(unexpected()),
    })
}

/// Every label and tag on the indexed drives with how many items have it, most used first, and how many items
/// have a comment. An older service closes the pipe on it: an Io error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn marks() -> Result<proto::MarkCounts, Error> {
    call_pooled(marks_ref)
}

/// One request, one answer; a pipe closed without one is an `UnexpectedEof`, as the others give.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`).
fn answer_ref(pipe: &Handle, request: &Request) -> Result<Message, Error> {
    ask_ref(pipe, request)?;
    match proto::read_frame(&mut Watched::new(pipe, STALL_LIMIT), MAX_FRAME).map_err(Error::Io)? {
        Some((kind, payload)) => message(kind, &payload),
        None => Err(Error::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the instant search service closed the connection",
        ))),
    }
}

/// `marks`, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn marks_ref(pipe: &Handle) -> Result<proto::MarkCounts, Error> {
    match answer_ref(pipe, &Request::Marks)? {
        Message::Marks(counts) => Ok(counts),
        _ => Err(unexpected()),
    }
}

/// `marks_ref`, for a test.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
#[cfg(test)]
pub(crate) fn marks_on(pipe: &Handle) -> Result<proto::MarkCounts, Error> {
    marks_ref(pipe)
}

/// The marked items right inside the folder `path`: their names, labels and tags, and whether each has a
/// comment (never its text). An older service closes the pipe on it: an Io error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn marks_in(path: &str) -> Result<Vec<proto::MarkedChild>, Error> {
    call_pooled(|pipe| marks_in_ref(pipe, path))
}

/// `marks_in`, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn marks_in_ref(pipe: &Handle, path: &str) -> Result<Vec<proto::MarkedChild>, Error> {
    match answer_ref(pipe, &Request::MarksIn { path: path.to_string() })? {
        Message::MarksIn { items } => Ok(items),
        _ => Err(unexpected()),
    }
}

/// `marks_in_ref`, for a test.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
#[cfg(test)]
pub(crate) fn marks_in_on(pipe: &Handle, path: &str) -> Result<Vec<proto::MarkedChild>, Error> {
    marks_in_ref(pipe, path)
}

/// Windows' shadow copies of every volume, newest first, with the times VSS took them (which only an
/// administrator, the service, may ask). An older service closes the pipe on it: an Io error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn snapshots() -> Result<Vec<crate::shadow::Snapshot>, Error> {
    call_pooled(|pipe| match answer_ref(pipe, &Request::Snapshots)? {
        Message::Snapshots { snapshots } => Ok(snapshots),
        _ => Err(unexpected()),
    })
}

/// Hands the running service a later build of itself: `exe`, the service executable that ships with the
/// app, and `signature`, its .sig file's text (update.rs). Ok(Some(version)) once the service has taken
/// it and is restarting into it; Ok(None) from a service from before it could update itself, which
/// hangs up on the request.
///
/// # Errors
///
/// `NotRunning`, `NoAccess` or `Untrusted` when the service can't be reached, `Io` when the request or `exe` can't be
/// sent (other than by the service hanging up, which is `Ok(None)`) or the answer can't be read, and `Service` when
/// the service answers with an error.
pub fn update(exe: &[u8], signature: &str) -> Result<Option<String>, Error> {
    pool_clear();
    update_on(connect()?, exe, signature)
}

/// `update` on a pipe it takes, which closes after.
///
/// # Errors
///
/// As `update`, for all but connecting.
pub(crate) fn update_on(pipe: Handle, exe: &[u8], signature: &str) -> Result<Option<String>, Error> {
    let answer = update_ref(&pipe, exe, signature);
    drop(pipe);
    answer
}

/// `update` on the pipe given.
///
/// # Errors
///
/// As `update`, for all but connecting.
fn update_ref(pipe: &Handle, exe: &[u8], signature: &str) -> Result<Option<String>, Error> {
    let mut io = Watched::new(pipe, UPDATE_STALL_LIMIT);
    let request = Request::Update {
        signature: signature.to_string(),
        size: exe.len() as u64,
    };
    let hung_up = |e: &io::Error| matches!(e.raw_os_error(), Some(109 | 232)); // ERROR_BROKEN_PIPE, ERROR_NO_DATA
    match proto::write_request(&mut io, &request).and_then(|()| io.write_all(exe)) {
        Ok(()) => {}
        Err(e) if hung_up(&e) => return Ok(None),
        Err(e) => return Err(Error::Io(e)),
    }
    match proto::read_frame(&mut io, MAX_FRAME).map_err(Error::Io)? {
        None => Ok(None),
        Some((kind, payload)) => match message(kind, &payload)? {
            Message::Updating { version } => Ok(Some(version)),
            _ => Err(unexpected()),
        },
    }
}

/// After an update: waits for the service to answer as `version`, up to `limit`.
///
/// # Errors
///
/// `Io` of kind `TimedOut` when the service hasn't answered as `version` by `limit`, and the errors of `status` that
/// don't mean it is stopping or not up yet (`NoAccess`, `Untrusted`, `Service`).
pub fn wait_for_version(version: &str, limit: std::time::Duration) -> Result<Status, Error> {
    let started = std::time::Instant::now();
    loop {
        match status() {
            Ok(status) if status.version == version => return Ok(status),
            // Still the old one, stopping, or not up yet.
            Ok(_) | Err(Error::NotRunning | Error::Io(_)) => {}
            Err(e) => return Err(e),
        }
        if started.elapsed() > limit {
            return Err(Error::Io(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("the instant search service didn't come back as version {version}"),
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

pub enum Event {
    /// The roots the index answers for, and those it doesn't (to search some other way).
    Plan {
        indexed: Vec<String>,
        skipped: Vec<String>,
    },
    Hits(Vec<Hit>),
    /// `elapsed` is the service's own time, in ms.
    /// `fuzzy`: nothing matched as typed, and these were close matches.
    Done {
        count: u64,
        limited: bool,
        elapsed: f64,
        fuzzy: bool,
    },
}

/// Runs a search, handing each event to `on` as it arrives; `on` returns false to stop listening
/// (closing the pipe stops the service's work too).
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn search(request: &SearchRequest, on: impl FnMut(Event) -> bool) -> Result<(), Error> {
    search_on(connect()?, request, on)
}

/// [`search`], which another thread can end at once with [`Cancel::cancel`] (a newer key press): the read it
/// waits in is cancelled and the pipe closed, so the service (from 0.12) stops scanning for it. An older service
/// finds the pipe closed at its next write, as before. Ending it this way is not an error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`). Ending the search with `cancel` is not an error; a service that stops answering for
/// `STALL_LIMIT` is (`Io`, of kind `TimedOut`).
pub fn search_until(request: &SearchRequest, cancel: &Cancel, on: impl FnMut(Event) -> bool) -> Result<(), Error> {
    if cancel.is_cancelled() {
        return Ok(());
    }
    search_on_until(connect()?, request, cancel, on)
}

/// Ends a [`search_until`] from another thread.
#[derive(Default)]
pub struct Cancel(std::sync::Mutex<CancelState>);

#[derive(Default)]
struct CancelState {
    cancelled: bool,
    /// The thread waiting for the service's answer, while it waits.
    reader: Option<Handle>,
}

impl Cancel {
    /// Marks the search ended, and cancels the read its thread waits in. A read about to begin isn't caught
    /// (the search then ends at the service's next answer, as `on` would end it).
    pub fn cancel(&self) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.cancelled = true;
        if let Some(reader) = &state.reader {
            // SAFETY: `reader` is an open thread handle, and the lock keeps it open during the call.
            let _ = unsafe { CancelSynchronousIo(reader.0) };
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).cancelled
    }

    /// This thread waits for answers until the guard goes; None when the search was ended already.
    fn reading(&self) -> Option<Reading<'_>> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.cancelled {
            return None;
        }
        // SAFETY: the calls take no pointers: a handle to this thread is asked for.
        let thread = unsafe { OpenThread(THREAD_TERMINATE, false, GetCurrentThreadId()) };
        state.reader = thread.ok().map(Handle);
        Some(Reading { cancel: self })
    }
}

/// See [`Cancel::reading`].
struct Reading<'a> {
    cancel: &'a Cancel,
}

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        // Closes the handle under the lock, so `cancel` never uses a closed one.
        self.cancel.0.lock().unwrap_or_else(PoisonError::into_inner).reader = None;
    }
}

/// `search`, on a pipe it takes.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request. `on` returning false ends the search without an error.
pub(crate) fn search_on(pipe: Handle, request: &SearchRequest, on: impl FnMut(Event) -> bool) -> Result<(), Error> {
    search_on_until(pipe, request, &Cancel::default(), on)
}

/// `search_until`, on a pipe it takes.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request. Ending the search with `cancel`, or `on` returning false, is not an
/// error.
pub(crate) fn search_on_until(
    pipe: Handle,
    request: &SearchRequest,
    cancel: &Cancel,
    mut on: impl FnMut(Event) -> bool,
) -> Result<(), Error> {
    let pipe = ask(pipe, &Request::Search(request.clone()))?;
    let Some(_reading) = cancel.reading() else {
        return Ok(());
    };
    let mut io = Watched::new(&pipe, STALL_LIMIT);
    loop {
        let frame = match proto::read_frame(&mut io, MAX_FRAME) {
            Ok(frame) => frame,
            Err(_) if cancel.is_cancelled() => return Ok(()),
            Err(e) => return Err(Error::Io(e)),
        };
        let Some((kind, payload)) = frame else { break };
        if cancel.is_cancelled() {
            return Ok(());
        }
        let event = if kind == FRAME_HITS {
            Event::Hits(proto::decode_hits(&payload)?)
        } else {
            match message(kind, &payload)? {
                Message::Plan { indexed, skipped } => Event::Plan { indexed, skipped },
                Message::Done {
                    count,
                    limited,
                    elapsed,
                    fuzzy,
                } => Event::Done {
                    count,
                    limited,
                    elapsed,
                    fuzzy,
                },
                _ => return Err(unexpected()),
            }
        };
        let done = matches!(event, Event::Done { .. });
        if !on(event) || done {
            return Ok(());
        }
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "the instant search service closed the connection",
    )))
}

/// Whether the service is registered with Windows (running or not).
#[must_use]
pub fn installed() -> bool {
    // SAFETY: both handles are closed here, once each, after their last use; the service's name ends in a NUL, and the
    // temporary that holds it lives until `OpenServiceW` has returned.
    unsafe {
        let Ok(manager) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else {
            return false;
        };
        let service = OpenServiceW(
            manager,
            PCWSTR(wide(crate::SERVICE_NAME).as_ptr()),
            SERVICE_QUERY_STATUS,
        );
        if let Ok(service) = service {
            let _ = CloseServiceHandle(service);
        }
        let _ = CloseServiceHandle(manager);
        service.is_ok()
    }
}

/// Why the service's executable couldn't be run elevated, or what it couldn't do once it was.
#[derive(Debug, thiserror::Error)]
pub enum ElevatedError {
    /// Windows' prompt was declined.
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] io::Error),
    /// It ran, and this failed.
    #[error(transparent)]
    Step(#[from] StepError),
}

/// Runs `exe args` elevated (Windows shows the UAC prompt over `owner`) and waits for it to finish: its exit code.
///
/// # Errors
///
/// `Cancelled` when the UAC prompt is declined, and `Io` when `exe` can't be started, or its exit code can't be read.
pub(crate) fn run_elevated(exe: &Path, args: &str, owner: Option<isize>) -> Result<u32, ElevatedError> {
    let verb = wide("runas");
    let file = wide(exe);
    let params = wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: num::size_u32::<SHELLEXECUTEINFOW>(),
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND(owner.unwrap_or(0) as *mut _),
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` has its size set and points to `verb`, `file` and `params`, NUL-terminated strings that outlive
    // the call.
    if let Err(e) = unsafe { ShellExecuteExW(&raw mut info) } {
        return Err(if e.code() == ERROR_CANCELLED.to_hresult() {
            ElevatedError::Cancelled
        } else {
            os_error(e).into()
        });
    }
    let process = Handle(info.hProcess);
    let mut code = 0;
    // SAFETY: `process` owns the handle `ShellExecuteExW` gave (asked for with `SEE_MASK_NOCLOSEPROCESS`) until it
    // drops, after this; `code` is a local the call writes.
    unsafe {
        WaitForSingleObject(process.0, INFINITE);
        GetExitCodeProcess(process.0, &raw mut code).map_err(os_error)?;
    }
    Ok(code)
}

/// Installs and starts the service for the current user, from the executable bundled with the app:
/// `package` is the Microsoft Store copy's package family, when it's that one (store.rs).
///
/// # Errors
///
/// `Io` when the user's SID can't be read or `bundled` can't be run elevated, `Cancelled` when the prompt is
/// declined, and `Step` when the installer fails at a step.
pub fn enable(bundled: &Path, owner: Option<isize>, package: Option<&str>) -> Result<(), ElevatedError> {
    let sid = win::current_user_sid()?;
    match run_elevated(bundled, &install_args(&sid, package), owner)? {
        0 => Ok(()),
        code => Err(StepError::from_exit_code(code).into()),
    }
}

fn install_args(sid: &str, package: Option<&str>) -> String {
    let package = package.map_or(String::new(), |family| format!(" --package {family}"));
    format!("install --allow-sid {sid}{package}")
}

/// Stops and removes the service and its snapshots.
///
/// # Errors
///
/// As `enable`.
pub fn disable(bundled: &Path, owner: Option<isize>) -> Result<(), ElevatedError> {
    match run_elevated(bundled, "uninstall", owner)? {
        0 => Ok(()),
        code => Err(StepError::from_exit_code(code).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_store_package_only_for_the_stores_copy() {
        assert_eq!(
            install_args("S-1-5-21-1-2-3-1001", None),
            "install --allow-sid S-1-5-21-1-2-3-1001"
        );
        assert_eq!(
            install_args("S-1-5-21-1-2-3-1001", Some("Glint.Test_4cqh9yg7jc6m4")),
            "install --allow-sid S-1-5-21-1-2-3-1001 --package Glint.Test_4cqh9yg7jc6m4"
        );
    }

    fn served(tag: &str) -> (String, crate::pipe::Server) {
        use crate::tree::{ROOT, RecordState, make_ref};
        let mut tree = crate::tree::Tree::default();
        tree.set_record(
            ROOT,
            &RecordState {
                seq: 5,
                dir: true,
                ..Default::default()
            },
        );
        tree.set_record(
            20,
            &RecordState {
                seq: 1,
                dir: true,
                names: vec![(make_ref(ROOT, 5), "Users".into())],
                ..Default::default()
            },
        );
        let name = format!(r"\\.\pipe\shadui-index-test-client-{tag}-{}", std::process::id());
        let me = win::current_user_sid().unwrap();
        let dacl = format!("{}(A;;GA;;;{me})", crate::pipe::sddl(&[]));
        let engine = crate::engine::Engine::with_tree('T', tree);
        (name.clone(), crate::pipe::serve_on(&name, engine, &dacl, None).unwrap())
    }

    #[test]
    fn marks_over_a_real_pipe_answer_counts_that_decode() {
        let (name, server) = served("marks");
        let pipe = connect_to(&name, &|_: &str| true).unwrap();
        assert!(marks_on(&pipe).is_ok());
        server.stop();
    }

    #[test]
    fn marks_in_over_a_real_pipe_answers_or_says_why_never_unexpected() {
        let (name, server) = served("marks-in");
        for path in [r"T:\Users", r"T:\Nowhere"] {
            let said = marks_in_on(&connect_to(&name, &|_: &str| true).unwrap(), path);
            assert!(matches!(said, Ok(_) | Err(Error::Service(_))), "{said:?}");
        }
        server.stop();
    }

    #[test]
    fn marks_against_a_pipe_nobody_serves_is_the_error_connecting_gives() {
        let name = format!(r"\\.\pipe\shadui-index-test-client-nobody-{}", std::process::id());
        assert!(matches!(connect_to(&name, &|_: &str| true), Err(Error::NotRunning)));
    }

    /// A connection to a pipe the test serves by hand: the app's end, and the service's.
    fn by_hand(tag: &str) -> (Handle, Handle) {
        use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
        use windows::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
            PIPE_WAIT,
        };
        let name = format!(r"\\.\pipe\shadui-index-test-client-{tag}-{}", std::process::id());
        // SAFETY: the name ends in a NUL, and the temporary that holds it lives until the call has returned; without
        // security attributes the pipe gets the default descriptor, which lets the user who made it in.
        let service = Handle(unsafe {
            CreateNamedPipeW(
                PCWSTR(wide(&name).as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                1 << 16,
                1 << 16,
                0,
                None,
            )
        });
        assert!(!service.0.is_invalid());
        let app = connect_to(&name, &|_: &str| true).unwrap();
        // SAFETY: `service` is the open instance made above, and the app is connected to it, so the call returns at
        // once.
        let _ = unsafe { ConnectNamedPipe(service.0, None) };
        (app, service)
    }

    /// Runs `ask` on a thread of its own whose exchanges give up after `limit`: what it returned, and how long it took.
    fn asking<T: Send + 'static>(
        limit: Duration,
        ask: impl FnOnce() -> T + Send + 'static,
    ) -> std::thread::JoinHandle<(T, Duration)> {
        std::thread::spawn(move || {
            TEST_LIMIT.set(Some(limit));
            let started = Instant::now();
            (ask(), started.elapsed())
        })
    }

    /// The request the app sent, read on the service's end.
    fn request_on(service: &Handle) -> Request {
        proto::read_request(&mut PipeIo(service)).unwrap()
    }

    /// Given up on by the watchdog: its own `TimedOut`, which carries no OS error (a cancelled call's does).
    fn timed_out<T>(said: &Result<T, Error>) -> bool {
        matches!(said, Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut && e.raw_os_error().is_none())
    }

    fn search_request() -> SearchRequest {
        SearchRequest {
            query: "pdf".into(),
            roots: vec![r"T:\".into()],
            hidden: false,
            exclude: vec![],
            max_results: None,
            matching: proto::SearchMatching::default(),
            answer: proto::SearchAnswer::default(),
        }
    }

    /// A service that takes a request and never answers: the call gives up at the limit, and its connection is
    /// neither asked again on a new one nor kept for the next call.
    #[test]
    fn a_service_that_never_answers_is_given_up_on_and_its_connection_dropped() {
        let (app, service) = by_hand("silent");
        let pooled = app.0;
        pool_put(app);
        let limit = Duration::from_millis(300);
        let asked = asking(limit, || call_pooled(status_ref));
        assert_eq!(request_on(&service), Request::Status);
        let (said, took) = asked.join().unwrap();
        assert!(timed_out(&said), "{said:?}");
        assert!(took >= limit && took < limit + Duration::from_secs(2), "{took:?}");
        let pool = POOL.lock().unwrap();
        assert!(
            pool.iter().all(|entry| entry.pipe.0 != pooled),
            "kept for the next call"
        );
    }

    /// A service that stops reading the update's executable halfway: the hand-off gives up too.
    #[test]
    fn an_update_the_service_stops_reading_is_given_up_on() {
        let (app, service) = by_hand("deaf");
        let limit = Duration::from_millis(300);
        let asked = asking(limit, move || update_on(app, &vec![b'M'; 4 << 20], "c2ln"));
        assert!(matches!(request_on(&service), Request::Update { size, .. } if size == 4 << 20));
        let (said, took) = asked.join().unwrap();
        assert!(timed_out(&said), "{said:?}");
        assert!(took < limit + Duration::from_secs(2), "{took:?}");
    }

    /// An answer that keeps coming, a frame at a time, for longer than the limit in all: never cut off.
    #[test]
    fn a_streamed_answer_that_keeps_coming_is_not_cut_off() {
        let (app, service) = by_hand("stream");
        let limit = Duration::from_secs(1);
        let asked = asking(limit, move || {
            let mut hits = 0;
            let said = search_on(app, &search_request(), |event| {
                if let Event::Hits(batch) = event {
                    hits += batch.len();
                }
                true
            });
            said.map(|()| hits)
        });
        assert!(matches!(request_on(&service), Request::Search(_)));
        let mut io = PipeIo(&service);
        let plan = Message::Plan {
            indexed: vec![r"T:\".into()],
            skipped: vec![],
        };
        proto::write_message(&mut io, &plan).unwrap();
        let hit = Hit {
            path: r"T:\report.pdf".into(),
            dir: false,
            size: 1000,
            modified: 0,
            attrs: 0x20,
            by: 0,
        };
        let mut batch = Vec::new();
        proto::encode_hit(&mut batch, &hit);
        for _ in 0..16 {
            std::thread::sleep(limit / 8);
            proto::write_frame(&mut io, FRAME_HITS, &batch).unwrap();
        }
        let done = Message::Done {
            count: 16,
            limited: false,
            elapsed: 1.0,
            fuzzy: false,
        };
        proto::write_message(&mut io, &done).unwrap();
        let (said, took) = asked.join().unwrap();
        assert_eq!(said.unwrap(), 16);
        assert!(took > limit, "{took:?}");
    }

    /// `Cancel` ends a search the service hasn't answered at once, and not as an error; a search nobody cancels gives
    /// up at the limit, as one.
    #[test]
    fn cancel_ends_a_search_without_an_error_and_a_stall_with_one() {
        let (app, service) = by_hand("cancelled");
        let cancel = std::sync::Arc::new(Cancel::default());
        let asked = {
            let cancel = cancel.clone();
            asking(STALL_LIMIT, move || {
                search_on_until(app, &search_request(), &cancel, |_| true)
            })
        };
        assert!(matches!(request_on(&service), Request::Search(_)));
        // Cancelled only once it waits for the answer (before, it would end without reading at all), and then until
        // it has ended: a cancel that comes as the read is about to begin isn't caught (`Cancel::cancel`).
        let sent = Instant::now();
        let waiting = || cancel.0.lock().is_ok_and(|state| state.reader.is_some());
        while !waiting() && sent.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(waiting(), "the search never waited for its answer");
        while !asked.is_finished() && sent.elapsed() < Duration::from_secs(5) {
            cancel.cancel();
            std::thread::sleep(Duration::from_millis(50));
        }
        let (said, took) = asked.join().unwrap();
        assert!(said.is_ok(), "{said:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");

        let (app, service) = by_hand("stalled");
        let limit = Duration::from_millis(300);
        let asked = asking(limit, move || {
            search_on_until(app, &search_request(), &Cancel::default(), |_| true)
        });
        assert!(matches!(request_on(&service), Request::Search(_)));
        let (said, took) = asked.join().unwrap();
        assert!(timed_out(&said), "{said:?}");
        assert!(took >= limit, "{took:?}");
    }

    /// A frame whose length promises more than comes before the service hangs up fails as it always did: at once,
    /// with `UnexpectedEof`.
    #[test]
    fn a_frame_cut_short_fails_as_before() {
        let (app, service) = by_hand("cut");
        let asked = asking(STALL_LIMIT, move || status_on(app));
        assert_eq!(request_on(&service), Request::Status);
        let mut io = PipeIo(&service);
        // A frame of 1000 bytes (and its kind), of which the kind and 10 bytes come.
        io.write_all(&1001u32.to_le_bytes()).unwrap();
        io.write_all(&[FRAME_JSON; 11]).unwrap();
        drop(service);
        let (said, took) = asked.join().unwrap();
        assert!(
            matches!(&said, Err(Error::Io(e)) if e.kind() == io::ErrorKind::UnexpectedEof),
            "{said:?}"
        );
        assert!(took < Duration::from_secs(5), "{took:?}");
    }
}
