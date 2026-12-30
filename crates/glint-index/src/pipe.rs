//! The named pipe the service answers on. Only SYSTEM, administrators and the users who turned instant
//! search on may open it, and none of them may create an instance, so no other process can impersonate the
//! service.

use crate::Names;
use crate::engine::Engine;
use crate::proto::{self, Message, Request};
use crate::update::{self, UpdateError, Updater};
use crate::win::{self, Handle, SecurityDescriptor, os_error, wide};
use crate::wtf8::Wtf8Buf;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects};
use windows::core::PCWSTR;

/// Read and write (`FILE_GENERIC_READ | FILE_GENERIC_WRITE`) without `FILE_CREATE_PIPE_INSTANCE` (0x4).
const USER_ACCESS: u32 = (0x0012_0089 | 0x0012_0116) & !0x4;

/// The pipe's DACL: full control for SYSTEM and administrators, read and write for each allowed user.
/// Protected (P), so nothing is inherited.
pub(crate) fn sddl(allowed: &[String]) -> String {
    let mut sddl = String::from("D:P(A;;GA;;;SY)(A;;GA;;;BA)");
    for sid in allowed.iter().filter(|s| win::is_sid(s)) {
        let _ = write!(sddl, "(A;;0x{USER_ACCESS:x};;;{sid})");
    }
    sddl
}

/// Reads and writes a pipe handle as a byte stream.
pub(crate) struct PipeIo<'a>(pub &'a Handle);

fn is_pipe_eof(e: &windows::core::Error) -> bool {
    e.code() == ERROR_BROKEN_PIPE.to_hresult() || e.code() == ERROR_PIPE_NOT_CONNECTED.to_hresult()
}

/// Whether a write failed because the client closed its end.
fn client_closed(e: &io::Error) -> bool {
    [ERROR_NO_DATA, ERROR_BROKEN_PIPE]
        .iter()
        .any(|code| e.raw_os_error() == Some(code.0.cast_signed()))
}

/// `limit` in milliseconds as a wait takes it, never as long as `INFINITE` (`u32::MAX`).
fn wait_ms(limit: Duration) -> u32 {
    u32::try_from(limit.as_millis()).map_or(u32::MAX - 1, |ms| ms.min(u32::MAX - 1))
}

impl Read for PipeIo<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read = 0;
        let len = buf.len().min(u32::MAX as usize);
        // SAFETY: the pipe is open as long as the borrowed `Handle`; it isn't opened for overlapped I/O, so the read is
        // over when the call returns; the buffer goes as a slice and `read` is a local.
        match unsafe { ReadFile(self.0.raw(), Some(&mut buf[..len]), Some(&raw mut read), None) } {
            Ok(()) => Ok(read as usize),
            Err(e) if is_pipe_eof(&e) => Ok(0),
            Err(e) => Err(os_error(e)),
        }
    }
}

impl Write for PipeIo<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut written = 0;
        let len = buf.len().min(1 << 30);
        // SAFETY: the pipe is open as long as the borrowed `Handle`; it isn't opened for overlapped I/O, so the write
        // is over when the call returns; the bytes go as a slice and `written` is a local.
        unsafe { WriteFile(self.0.raw(), Some(&buf[..len]), Some(&raw mut written), None) }.map_err(os_error)?;
        Ok(written as usize)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The listening pipe; stop it to close it.
pub(crate) struct Server {
    stopping: Arc<AtomicBool>,
    stop_event: Arc<Handle>,
    thread: Option<JoinHandle<()>>,
}

/// A manual-reset event that starts unsignaled.
///
/// # Errors
///
/// When Windows can't create the event.
fn manual_event() -> io::Result<Handle> {
    // SAFETY: the call takes no pointer of ours: an unnamed event with default security.
    let h = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(os_error)?;
    // SAFETY: `CreateEventW` just returned this handle, which nothing else owns or closes.
    Ok(unsafe { Handle::from_raw(h) })
}

/// One instance of the pipe `name` with the descriptor `sd`; the first of them if `first`, and `overlapped` for
/// asynchronous I/O.
///
/// # Errors
///
/// When Windows can't create the pipe instance, as when `first` is set and something else serves `name` already.
fn instance_ex(name: &str, sd: &SecurityDescriptor, first: bool, overlapped: bool) -> io::Result<Handle> {
    let attributes = sd.attributes();
    // The first instance must be ours: if anything else already serves the name, fail.
    let mut mode = PIPE_ACCESS_DUPLEX;
    if first {
        mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    if overlapped {
        mode |= FILE_FLAG_OVERLAPPED;
    }
    // SAFETY: the name ends in a NUL, and the temporary that holds it lives until the call has returned; `attributes`
    // is a local that outlives it too, and points to `sd`'s descriptor, which the borrow keeps alive.
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide(name).as_ptr()),
            mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            1 << 19,
            1 << 19,
            0,
            Some(&raw const attributes),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `CreateNamedPipeW` just returned this handle, which nothing else owns or closes.
    Ok(unsafe { Handle::from_raw(handle) })
}

/// Reads and writes an overlapped server pipe handle with bounded timeouts, waking at once on `stop`.
/// It never polls in a sleep loop and never leaves a pending IRP that refers to stack memory.
struct OverlappedPipe<'a> {
    pipe: &'a Handle,
    event: &'a Handle,
    stop: &'a Handle,
    /// When what is being read (a request, or an update's executable) must be in: no read waits past it, and none
    /// starts after it. A client sending a byte at a time gets no longer than one sending it all at once.
    read_deadline: Instant,
    /// How long each write may wait for a client that stopped reading. A whole answer has no limit, because
    /// one can stream for minutes to an app that checks each match as it reads.
    write_timeout: Duration,
}

/// What a read that runs past `OverlappedPipe::read_deadline` fails with.
fn request_timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "timed out waiting for request")
}

impl Read for OverlappedPipe<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let left = self
            .read_deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(request_timed_out)?;
        let len = buf.len().min(u32::MAX as usize);
        let mut ov = OVERLAPPED {
            hEvent: self.event.raw(),
            ..Default::default()
        };
        // SAFETY: the event is this value's own, open as long as it is.
        let _ = unsafe { ResetEvent(self.event.raw()) };
        let mut transferred = 0u32;
        // SAFETY: `ov` and `buf` outlive the read: when it is left pending, every path below waits for it to finish (or
        // cancels it and then waits) before either goes.
        match unsafe { ReadFile(self.pipe.raw(), Some(&mut buf[..len]), None, Some(&raw mut ov)) } {
            Ok(()) => {
                // SAFETY: `ov` is the structure this read was started with, and with `true` the call returns only once
                // the read is over; `transferred` is a local.
                match unsafe { GetOverlappedResult(self.pipe.raw(), &raw const ov, &raw mut transferred, true) } {
                    Ok(()) => Ok(transferred as usize),
                    Err(e) if is_pipe_eof(&e) => Ok(0),
                    Err(e) => Err(os_error(e)),
                }
            }
            Err(e) if is_pipe_eof(&e) => Ok(0),
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                let handles = [self.event.raw(), self.stop.raw()];
                let timeout_ms = wait_ms(left);
                // SAFETY: both handles are open events, passed as a slice.
                let wait = unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) };
                if wait == WAIT_OBJECT_0 {
                    // SAFETY: `ov` is the structure this read was started with, and with `true` the call returns only
                    // once the read is over; `transferred` is a local.
                    match unsafe { GetOverlappedResult(self.pipe.raw(), &raw const ov, &raw mut transferred, true) } {
                        Ok(()) => Ok(transferred as usize),
                        Err(e) if is_pipe_eof(&e) => Ok(0),
                        Err(e) => Err(os_error(e)),
                    }
                } else {
                    // Cancel pending IRP and wait for completion before `ov` and `buf` leave scope.
                    // SAFETY: the read is cancelled by its own `ov`, and with `true` `GetOverlappedResult` returns only
                    // once it is over (done or cancelled): after this nothing can write to `buf` or `ov`.
                    let res = unsafe {
                        let _ = CancelIoEx(self.pipe.raw(), Some(&raw const ov));
                        GetOverlappedResult(self.pipe.raw(), &raw const ov, &raw mut transferred, true)
                    };
                    if wait.0 == WAIT_OBJECT_0.0 + 1 {
                        return Ok(0);
                    }
                    if wait == WAIT_TIMEOUT && res.is_ok() && transferred > 0 {
                        return Ok(transferred as usize);
                    }
                    Err(request_timed_out())
                }
            }
            Err(e) => Err(os_error(e)),
        }
    }
}

impl Write for OverlappedPipe<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = buf.len().min(1 << 30);
        let mut ov = OVERLAPPED {
            hEvent: self.event.raw(),
            ..Default::default()
        };
        // SAFETY: the event is this value's own, open as long as it is.
        let _ = unsafe { ResetEvent(self.event.raw()) };
        let mut transferred = 0u32;
        // SAFETY: `ov` and `buf` outlive the write: when it is left pending, every path below waits for it to finish
        // (or cancels it and then waits) before either goes.
        match unsafe { WriteFile(self.pipe.raw(), Some(&buf[..len]), None, Some(&raw mut ov)) } {
            Ok(()) => {
                // SAFETY: `ov` is the structure this write was started with, and with `true` the call returns only once
                // the write is over; `transferred` is a local.
                unsafe { GetOverlappedResult(self.pipe.raw(), &raw const ov, &raw mut transferred, true) }
                    .map_err(os_error)?;
                Ok(transferred as usize)
            }
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                // The stop too: `Server::stop` waits for the workers, and a client that stopped reading
                // mustn't hold it up for the whole timeout.
                let handles = [self.event.raw(), self.stop.raw()];
                let timeout_ms = wait_ms(self.write_timeout);
                // SAFETY: both handles are open events, passed as a slice.
                let wait = unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) };
                if wait == WAIT_OBJECT_0 {
                    // SAFETY: `ov` is the structure this write was started with, and with `true` the call returns only
                    // once the write is over; `transferred` is a local.
                    unsafe { GetOverlappedResult(self.pipe.raw(), &raw const ov, &raw mut transferred, true) }
                        .map_err(os_error)?;
                    Ok(transferred as usize)
                } else {
                    // SAFETY: the write is cancelled by its own `ov`, and with `true` `GetOverlappedResult` returns
                    // only once it is over (done or cancelled): after this nothing can read `buf` or write `ov`.
                    let res = unsafe {
                        let _ = CancelIoEx(self.pipe.raw(), Some(&raw const ov));
                        GetOverlappedResult(self.pipe.raw(), &raw const ov, &raw mut transferred, true)
                    };
                    if res.is_ok() && transferred > 0 {
                        return Ok(transferred as usize);
                    }
                    Err(io::Error::new(io::ErrorKind::TimedOut, "timed out writing response"))
                }
            }
            Err(e) => Err(os_error(e)),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Serves the engine to the `allowed` users; `updater` when this is the installed service, which can
/// update itself (update.rs).
///
/// # Errors
///
/// When the pipe can't be served without the protected prefix either. That error is returned, and the failure under
/// the prefix is logged. A protected pipe that opened but whose listening thread can't start is returned as it is,
/// not retried on the unprotected name.
pub(crate) fn serve(engine: Arc<Engine>, allowed: &[String], updater: Option<Arc<Updater>>) -> io::Result<Server> {
    let sddl = sddl(allowed);
    let [protected, unprotected] = Names::CURRENT.pipes;
    serve_names(engine, protected, unprotected, &sddl, updater)
}

/// `serve`, with the two pipe names to try: `protected` first, and `unprotected` only when the pipe under the
/// protected prefix can't be served. A listening thread that can't start is reported as it is.
///
/// # Errors
///
/// As `serve`, with the unprotected name's error when both fail.
fn serve_names(
    engine: Arc<Engine>,
    protected: &str,
    unprotected: &str,
    sddl: &str,
    updater: Option<Arc<Updater>>,
) -> io::Result<Server> {
    match serve_on(protected, engine.clone(), sddl, updater.clone()) {
        Ok(server) => Ok(server),
        Err(ServeError::Pipe(e)) => {
            engine.log.line(&format!(
                "can't serve under the protected prefix ({e}); serving on {unprotected}"
            ));
            serve_on(unprotected, engine, sddl, updater).map_err(Into::into)
        }
        // The protected pipe opened; only the thread that would listen on it didn't start.
        Err(ServeError::Listener(e)) => Err(e),
    }
}

/// Connections answered at once. Further connections, for example from a stuck or hostile local program,
/// are told the service is busy instead of getting a worker.
const MAX_CLIENTS: usize = 32;
/// Above this many active connections, close after each reply instead of keeping idle connections open.
const KEEPALIVE_SOFT_LIMIT: usize = MAX_CLIENTS / 2;
/// How long a client has to send the whole of its first request once connected.
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// How long a pooled keepalive connection waits for the whole of a follow-up request before closing.
const IDLE_KEEPALIVE: Duration = Duration::from_secs(30);
/// How long an update's executable, at most `update::MAX_SIZE`, has to arrive once its request has.
const EXE_WAIT: Duration = Duration::from_secs(60);
/// Maximum time a write may block on a client that stopped reading.
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// Idle worker threads exit after this long without a new connection.
const WORKER_IDLE_EXIT: Duration = Duration::from_secs(60);

struct PoolState {
    queue: VecDeque<Handle>,
    idle_workers: usize,
    total_workers: usize,
    closed: bool,
}

struct WorkerPool {
    state: Mutex<PoolState>,
    cv: Condvar,
    engine: Arc<Engine>,
    updater: Option<Arc<Updater>>,
    stopping: Arc<AtomicBool>,
    stop_event: Arc<Handle>,
    active: Arc<AtomicUsize>,
}

impl WorkerPool {
    fn new(
        engine: Arc<Engine>,
        updater: Option<Arc<Updater>>,
        stopping: Arc<AtomicBool>,
        stop_event: Arc<Handle>,
        active: Arc<AtomicUsize>,
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(PoolState {
                queue: VecDeque::new(),
                idle_workers: 0,
                total_workers: 0,
                closed: false,
            }),
            cv: Condvar::new(),
            engine,
            updater,
            stopping,
            stop_event,
            active,
        })
    }

    fn dispatch(self: &Arc<Self>, pipe: Handle) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closed {
            self.active.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        state.queue.push_back(pipe);
        // Each waiting worker takes one connection, so another is needed once more wait than workers do.
        // (`idle_workers == 0` misses a worker that was woken but hasn't run yet: a second connection
        // then queues behind the first one's keep-alive, up to IDLE_KEEPALIVE.)
        let spawn = state.queue.len() > state.idle_workers && state.total_workers < MAX_CLIENTS;
        if spawn {
            state.total_workers += 1;
        }
        self.cv.notify_one();
        drop(state);

        if spawn {
            let pool = self.clone();
            if thread::Builder::new()
                .name("pipe-worker".into())
                .spawn(move || pool.worker_loop())
                .is_err()
            {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                state.total_workers = state.total_workers.saturating_sub(1);
                self.cv.notify_all();
            }
        }
    }

    fn worker_loop(self: Arc<Self>) {
        win::high_qos();
        let Ok(io_event) = manual_event() else {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.total_workers = state.total_workers.saturating_sub(1);
            self.cv.notify_all();
            return;
        };
        loop {
            let pipe = {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                let mut waited = false;
                loop {
                    if let Some(pipe) = state.queue.pop_front() {
                        break Some(pipe);
                    }
                    if state.closed || waited {
                        break None;
                    }
                    state.idle_workers += 1;
                    let (next, timeout) = self
                        .cv
                        .wait_timeout(state, WORKER_IDLE_EXIT)
                        .unwrap_or_else(PoisonError::into_inner);
                    state = next;
                    state.idle_workers -= 1;
                    waited = timeout.timed_out();
                }
            };
            let Some(pipe) = pipe else {
                break;
            };
            let answer = || {
                answer_connection(
                    pipe,
                    &io_event,
                    &self.stop_event,
                    &self.stopping,
                    &self.active,
                    &self.engine,
                    self.updater.as_deref(),
                );
            };
            // A panic only closes its own connection. If it ended this thread, `active` and `total_workers` would
            // stay too high. The service would then run out of connections, and `shutdown` would never return.
            self.engine.log.catch("answering a request", answer);
            self.active.fetch_sub(1, Ordering::SeqCst);
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.total_workers = state.total_workers.saturating_sub(1);
        self.cv.notify_all();
    }

    fn shutdown(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.closed = true;
        // Drain queued connections that have not started yet.
        let dropped = state.queue.len();
        state.queue.clear();
        if dropped > 0 {
            self.active.fetch_sub(dropped, Ordering::SeqCst);
        }
        self.cv.notify_all();
        drop(
            self.cv
                .wait_while(state, |s| s.total_workers > 0)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}

/// Why a pipe couldn't be served: the pipe itself, or the thread that would listen on it.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ServeError {
    /// The pipe: its DACL, its first instance, or an event.
    #[error(transparent)]
    Pipe(#[from] io::Error),
    /// The listening thread.
    #[error(transparent)]
    Listener(io::Error),
}

impl From<ServeError> for io::Error {
    fn from(e: ServeError) -> io::Error {
        match e {
            ServeError::Pipe(e) | ServeError::Listener(e) => e,
        }
    }
}

/// Serves `name` with the given DACL. Each connection gets an overlapped pipe instance, which takes
/// `FILE_CREATE_PIPE_INSTANCE`: SYSTEM and administrators have it, users never do.
///
/// # Errors
///
/// `ServeError::Pipe` when the DACL isn't valid, the first pipe instance can't be created (as when something else
/// serves `name`), or an event can't be created; `ServeError::Listener` when the listening thread can't start.
pub(crate) fn serve_on(
    name: &str,
    engine: Arc<Engine>,
    sddl: &str,
    updater: Option<Arc<Updater>>,
) -> Result<Server, ServeError> {
    let sd = SecurityDescriptor::from_sddl(sddl)?;
    let next = instance_ex(name, &sd, true, true)?;
    let stop_event = Arc::new(manual_event()?);
    let connect_event = manual_event()?;
    let stopping = Arc::new(AtomicBool::new(false));
    let active = Arc::new(AtomicUsize::new(0));
    let pool = WorkerPool::new(engine, updater, stopping.clone(), stop_event.clone(), active.clone());
    let listener = Listener {
        name: name.to_string(),
        sd,
        next,
        connect_event,
        stop_event: stop_event.clone(),
        stopping: stopping.clone(),
        active,
        pool,
    };
    let thread = thread::Builder::new()
        .name("pipe-listener".into())
        .spawn(move || listener.run())
        .map_err(ServeError::Listener)?;
    Ok(Server {
        stopping,
        stop_event,
        thread: Some(thread),
    })
}

/// The outcome of waiting for a client on the next pipe instance.
enum Connected {
    Client,
    /// The connect failed. The instance is replaced and nobody is served.
    Failed,
    Stopped,
}

/// State of the listening thread. It waits for a client on the next pipe instance, opens another instance for
/// the client after that, and hands the connected one to the worker pool.
struct Listener {
    name: String,
    sd: SecurityDescriptor,
    next: Handle,
    connect_event: Handle,
    stop_event: Arc<Handle>,
    stopping: Arc<AtomicBool>,
    active: Arc<AtomicUsize>,
    pool: Arc<WorkerPool>,
}

impl Listener {
    fn run(mut self) {
        // The listener and each worker run at high quality of service, as the pool that searches: in a service,
        // Windows would otherwise keep them to the efficient cores, where a connection could wait its turn.
        win::high_qos();
        while !self.stopping.load(Ordering::SeqCst) {
            let client = match self.wait_for_client() {
                Connected::Client => true,
                Connected::Failed => false,
                Connected::Stopped => break,
            };
            if self.stopping.load(Ordering::SeqCst) {
                break;
            }
            let Some(pipe) = self.replace_next() else {
                break;
            };
            if !client {
                continue;
            }
            if self.active.load(Ordering::SeqCst) >= MAX_CLIENTS {
                self.turn_away(&pipe);
                continue;
            }
            self.active.fetch_add(1, Ordering::SeqCst);
            self.pool.dispatch(pipe);
        }
        self.pool.shutdown();
    }

    /// Waits until a client connects to the next instance, or the service stops.
    fn wait_for_client(&self) -> Connected {
        let mut ov = OVERLAPPED {
            hEvent: self.connect_event.raw(),
            ..Default::default()
        };
        // SAFETY: the event is open as long as `connect_event`.
        let _ = unsafe { ResetEvent(self.connect_event.raw()) };
        // SAFETY: `next` is the open pipe instance, and `ov` outlives the connect: when it is left pending, both
        // paths below wait for it to finish (the second cancels it first) before `ov` goes.
        match unsafe { ConnectNamedPipe(self.next.raw(), Some(&raw mut ov)) } {
            Ok(()) => Connected::Client,
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Connected::Client,
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                let handles = [self.connect_event.raw(), self.stop_event.raw()];
                // SAFETY: both handles are open events, passed as a slice.
                let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                if wait == WAIT_OBJECT_0 {
                    let mut transferred = 0u32;
                    // SAFETY: `ov` is the structure this connect was started with, and with `true` the call returns
                    // only once it is over; `transferred` is a local.
                    let finished =
                        unsafe { GetOverlappedResult(self.next.raw(), &raw const ov, &raw mut transferred, true) };
                    if finished.is_ok() {
                        Connected::Client
                    } else {
                        Connected::Failed
                    }
                } else {
                    // SAFETY: the connect is cancelled by its own `ov`, and with `true` `GetOverlappedResult`
                    // returns only once it is over: after this nothing can write to `ov`.
                    unsafe {
                        let _ = CancelIoEx(self.next.raw(), Some(&raw const ov));
                        let mut transferred = 0u32;
                        let _ = GetOverlappedResult(self.next.raw(), &raw const ov, &raw mut transferred, true);
                    }
                    Connected::Stopped
                }
            }
            Err(_) => Connected::Failed,
        }
    }

    /// Opens the instance for the next client and returns the one that was waiting. Retries every second.
    /// `None` if the service stops meanwhile.
    fn replace_next(&mut self) -> Option<Handle> {
        loop {
            match instance_ex(&self.name, &self.sd, false, true) {
                Ok(fresh) => return Some(std::mem::replace(&mut self.next, fresh)),
                Err(e) => {
                    self.pool
                        .engine
                        .log
                        .line(&format!("can't open another pipe instance: {e}"));
                    if self.stopping.load(Ordering::SeqCst) {
                        return None;
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            }
        }
    }

    /// Tells the client on `pipe` that the service has all the connections it takes, and lets it go.
    fn turn_away(&self, pipe: &Handle) {
        // Small enough for the pipe's buffer, so the write never waits on the client.
        let mut busy_io = OverlappedPipe {
            pipe,
            event: &self.connect_event,
            stop: &self.stop_event,
            read_deadline: Instant::now(),
            write_timeout: Duration::from_secs(2),
        };
        // No FlushFileBuffers: it waits until the client reads, and a client that never does would
        // stop the listener. Closing (never DisconnectNamedPipe) leaves the message to be read.
        let _ = proto::write_message(
            &mut busy_io,
            &Message::Error {
                message: "The instant search service is busy; try again".into(),
            },
        );
    }
}

impl Server {
    pub(crate) fn stop(mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // SAFETY: the event is open as long as `self.stop_event`.
        unsafe {
            let _ = SetEvent(self.stop_event.raw());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Whether the client sends something within `limit` on a synchronous test handle.
#[cfg(test)]
fn request_arrives(pipe: &Handle, limit: Duration) -> bool {
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        match win::pipe_available(pipe) {
            Ok(0) => {}
            Ok(_) => return true,
            Err(_) => return false,
        }
        if started.elapsed() >= limit {
            return false;
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

/// Reads the executable that follows an Update request and hands it to the updater: its version, once
/// it's in place and this service is to stop. Read in full first, so the client hears why if it isn't.
///
/// # Errors
///
/// `TooBig` when `size` is past `update::MAX_SIZE`, `AnotherArriving` when another executable is being read, `CutShort`
/// when fewer than `size` bytes arrive, `NotInstalled` when there is no `updater`, and what the updater refuses
/// (`Updater::take`).
fn receive_update(
    io: &mut impl Read,
    signature: &str,
    size: u64,
    updater: Option<&Updater>,
) -> Result<String, UpdateError> {
    // One arriving at a time, so connections can't each hold an executable's worth of memory.
    static RECEIVING: AtomicBool = AtomicBool::new(false);
    if size > update::MAX_SIZE {
        return Err(UpdateError::TooBig(size));
    }
    if RECEIVING.swap(true, Ordering::SeqCst) {
        return Err(UpdateError::AnotherArriving);
    }
    let mut exe = vec![0u8; crate::num::usize_from_u64(size)];
    let arrived = io.read_exact(&mut exe).map_err(UpdateError::CutShort);
    RECEIVING.store(false, Ordering::SeqCst);
    arrived?;
    updater.ok_or(UpdateError::NotInstalled)?.take(&exe, signature)
}

/// Whether the client of a connection has gone (closed its end): an app typing fast closes the connection of
/// the search a newer key press replaced, and that search then stops (`Engine::search_until`). The pipe is asked
/// (`PeekNamedPipe`, which fails once the other end is closed) at most every 2 ms, by whichever of the search's
/// threads asks first; nothing else uses the pipe while the search runs.
struct ClientGone<'a> {
    pipe: &'a Handle,
    began: Instant,
    /// When the pipe was last asked, in µs since `began`.
    asked: AtomicU64,
    gone: AtomicBool,
}

impl<'a> ClientGone<'a> {
    const EVERY_US: u64 = 2_000;

    fn new(pipe: &'a Handle) -> Self {
        ClientGone {
            pipe,
            began: Instant::now(),
            asked: AtomicU64::new(0),
            gone: AtomicBool::new(false),
        }
    }

    fn check(&self) -> bool {
        if self.gone.load(Ordering::Relaxed) {
            return true;
        }
        let now = u64::try_from(self.began.elapsed().as_micros()).unwrap_or(u64::MAX);
        let asked = self.asked.load(Ordering::Relaxed);
        if now.saturating_sub(asked) < Self::EVERY_US
            || self
                .asked
                .compare_exchange(asked, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return false;
        }
        // A pipe whose other end is closed makes the call fail, which is what is looked for.
        let gone = win::pipe_available(self.pipe).is_err();
        if gone {
            self.gone.store(true, Ordering::Relaxed);
        }
        gone
    }
}

/// Answers a `Claim` or a `Portable`, once `recorded` says whether the copy of Glint that uses the service changed what
/// the service goes with. `now` is what the log says then.
///
/// # Errors
///
/// When the answer can't be written to the client.
fn answer_user(io: &mut impl Write, engine: &Engine, recorded: io::Result<bool>, now: &str) -> io::Result<()> {
    match recorded {
        Ok(true) => engine.log.line(now),
        Ok(false) => {}
        Err(e) => engine
            .log
            .line(&format!("couldn't keep the service for a copy that uses it: {e}")),
    }
    proto::write_message(io, &Message::Status(engine.status()))
}

/// Answers an `Update`: takes the executable that follows it, and says which version the service restarts into, or why
/// it didn't take it.
///
/// # Errors
///
/// When the answer can't be written to the client.
fn answer_update(
    io: &mut (impl Read + Write),
    signature: &str,
    size: u64,
    engine: &Engine,
    updater: Option<&Updater>,
) -> io::Result<()> {
    match receive_update(io, signature, size, updater) {
        Ok(version) => {
            engine.log.line(&format!("updating to {version}: restarting into it"));
            let answered = proto::write_message(io, &Message::Updating { version });
            // Only once the answer is out: finish-update waits for this process to stop, then
            // starts the service from the new executable.
            if let Some(u) = updater {
                u.stop.set();
            }
            answered
        }
        Err(why) => {
            engine.log.line(&format!("didn't take an update: {why}"));
            proto::write_message(
                io,
                &Message::Error {
                    message: format!("The instant search service didn't take the update: {why}"),
                },
            )
        }
    }
}

/// Serves one persistent connection across one or more framed requests until the client closes it,
/// idles out, the server stops, or an update completes.
fn answer_connection(
    pipe: Handle,
    io_event: &Handle,
    stop_event: &Handle,
    stopping: &AtomicBool,
    active: &AtomicUsize,
    engine: &Engine,
    updater: Option<&Updater>,
) {
    let mut io = OverlappedPipe {
        pipe: &pipe,
        event: io_event,
        stop: stop_event,
        read_deadline: Instant::now(),
        write_timeout: WRITE_TIMEOUT,
    };
    let mut handled = 0usize;
    loop {
        if stopping.load(Ordering::Acquire) {
            break;
        }
        io.read_deadline = Instant::now() + if handled == 0 { REQUEST_WAIT } else { IDLE_KEEPALIVE };
        let Ok(request) = proto::read_request(&mut io) else {
            break;
        };
        engine.asked.store(true, Ordering::Relaxed);
        let mut close_after = false;
        let result = match request {
            Request::Status => proto::write_message(&mut io, &Message::Status(engine.status())),
            Request::Search { search, wtf8 } => {
                let gone = ClientGone::new(&pipe);
                engine.search_until(&search, wtf8, &mut io, &|| gone.check())
            }
            Request::Sizes {
                path,
                count,
                on_disk,
                wide,
            } => {
                let answer = match engine.sizes(folder_named(path, wide).as_bytes(), count, on_disk) {
                    Ok(sizes) => Message::Sizes(sizes),
                    Err(why) => Message::error(&why),
                };
                proto::write_message(&mut io, &answer)
            }
            Request::Usage { usage, wtf8 } => engine.usage(&usage, wtf8, &mut io),
            Request::List { path, wide, wtf8 } => engine.list(folder_named(path, wide).as_bytes(), wtf8, &mut io),
            Request::History(request) => proto::write_message(&mut io, &Message::History(engine.history(&request))),
            Request::Claim => answer_user(
                &mut io,
                engine,
                crate::service::claim(),
                "an installed Glint uses the service: it stays until it is turned off",
            ),
            Request::Portable { program } => answer_user(
                &mut io,
                engine,
                crate::service::used_by(&program, engine),
                &format!("the portable Glint {program} uses the service"),
            ),
            Request::Tags => proto::write_message(&mut io, &Message::Tags { tags: engine.tags() }),
            Request::Marks { hidden, exclude } => {
                proto::write_message(&mut io, &Message::Marks(engine.marks(hidden, &exclude)))
            }
            Request::MarksIn { path } => {
                let answer = match engine.marks_in(&path) {
                    Ok(items) => Message::MarksIn { items },
                    Err(why) => Message::error(&why),
                };
                proto::write_message(&mut io, &answer)
            }
            Request::Snapshots => proto::write_message(
                &mut io,
                &match crate::shadow::list() {
                    Ok(snapshots) => Message::Snapshots { snapshots },
                    Err(why) => Message::error(&why),
                },
            ),
            Request::Update { signature, size } => {
                close_after = true;
                io.read_deadline = Instant::now() + EXE_WAIT;
                answer_update(&mut io, &signature, size, engine, updater)
            }
        };
        handled += 1;
        match result {
            Ok(()) => {}
            Err(e) if client_closed(&e) => {
                break;
            }
            Err(e) => {
                engine.log.line(&format!("answering a request failed: {e}"));
                break;
            }
        }
        if close_after || stopping.load(Ordering::Acquire) || active.load(Ordering::Relaxed) >= KEEPALIVE_SOFT_LIMIT {
            break;
        }
    }
    // Closing this non-reused server handle signals a clean ERROR_BROKEN_PIPE EOF to any client (old or new)
    // without discarding buffered bytes. No FlushFileBuffers first: it waits until the client reads, and
    // `Server::stop` waits for this worker.
    drop(pipe);
}

/// The folder a `Sizes` or `List` request names, in WTF-8. The UTF-16 units of `wide` name it as the disk does,
/// and an app from before sends only `path`.
fn folder_named(path: String, wide: Option<Vec<u16>>) -> Wtf8Buf {
    wide.map_or_else(|| Wtf8Buf::from(path), |units| Wtf8Buf::from_wide(&units))
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::client::{self, Error, Event};
    use crate::proto::{HistoryRequest, Kind, NO_PARENT, SearchAnswer, SearchMatching, SearchRequest, UsageRequest};
    use crate::tree::{ROOT, RecordState, Tree, make_ref};
    use crate::usn::{REASON_CLOSE, REASON_FILE_DELETE, REASON_RENAME_NEW_NAME, REASON_RENAME_OLD_NAME, UsnRecord};

    /// T:\Users\me\{report.pdf 1000 B, notes.txt 24 B}
    fn sample() -> Tree {
        let mut tree = Tree::default();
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
        tree.set_record(
            21,
            &RecordState {
                seq: 1,
                dir: true,
                names: vec![(make_ref(20, 1), "me".into())],
                ..Default::default()
            },
        );
        tree.set_record(
            22,
            &RecordState {
                seq: 1,
                size: 1000,
                modified: 133_000_000_000_000_000,
                attrs: 0x20,
                names: vec![(make_ref(21, 1), "report.pdf".into())],
                ..Default::default()
            },
        );
        tree.set_record(
            23,
            &RecordState {
                seq: 1,
                size: 24,
                names: vec![(make_ref(21, 1), "notes.txt".into())],
                ..Default::default()
            },
        );
        // A mark of what grew, with nothing changed since.
        tree.growth.mark(1_000, 1024);
        tree
    }

    fn test_pipe(tag: &str) -> String {
        format!(r"\\.\pipe\glint-index-test-{tag}-{}", std::process::id())
    }

    /// An app from before names a folder by its text alone, and a newer one by its UTF-16 units as well, which
    /// hold an unpaired surrogate as it is.
    #[test]
    fn a_folder_is_named_by_its_units_when_the_app_sends_them() {
        let units = [u16::from(b'C'), u16::from(b':'), u16::from(b'\\'), 0xD800];
        let text = String::from_utf16_lossy(&units);
        assert_eq!(folder_named(text.clone(), None), Wtf8Buf::from(text.as_str()));
        assert_eq!(folder_named(text, Some(units.to_vec())), Wtf8Buf::from_wide(&units));
    }

    /// The app ends a search while the service is still scanning (a newer key press): the client's wait ends at once
    /// without an error, and the service's side sees the client has gone.
    #[test]
    fn a_search_the_app_ends_closes_its_pipe_and_the_service_sees_it() {
        let name = test_pipe("cancel");
        let pipe = win::TestPipe::create(&name).unwrap();
        let cancel = Arc::new(client::Cancel::default());
        let app = {
            let (name, cancel) = (name.clone(), cancel.clone());
            thread::spawn(move || {
                let trust = |_: &str| true;
                let request = SearchRequest {
                    query: "pdf".into(),
                    roots: vec![r"T:\".into()],
                    hidden: false,
                    exclude: vec![],
                    max_results: None,
                    matching: SearchMatching::default(),
                    answer: SearchAnswer::default(),
                };
                let ended =
                    client::search_on_until(client::connect_to(&name, &trust).unwrap(), &request, &cancel, |_| true);
                (ended.is_ok(), Instant::now())
            })
        };
        // The service's side: the request arrives, and no answer comes yet (a scan of millions of names).
        let pipe = pipe.accept().unwrap();
        assert!(request_arrives(&pipe, Duration::from_secs(10)));
        assert!(matches!(
            proto::read_request(&mut PipeIo(&pipe)),
            Ok(Request::Search { .. })
        ));
        let gone = ClientGone::new(&pipe);
        thread::sleep(Duration::from_millis(50));
        assert!(!gone.check(), "the app still waits");
        let cancelled = Instant::now();
        cancel.cancel();
        let (ok, ended) = app.join().unwrap();
        assert!(ok, "ending it isn't an error");
        assert!(
            ended.duration_since(cancelled) < Duration::from_secs(2),
            "the wait ended at once"
        );
        let asked = Instant::now();
        while !gone.check() && asked.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(3));
        }
        assert!(gone.check(), "the service sees the client has gone");
    }

    /// A request sent a byte at a time, each byte well within any one read's wait, ends at the deadline for the whole
    /// of it; a read that starts after the deadline fails at once, though bytes are waiting.
    #[test]
    fn a_request_sent_a_byte_at_a_time_ends_at_its_deadline() {
        let name = test_pipe("trickle");
        let me = win::current_user_sid().unwrap();
        let sd = SecurityDescriptor::from_sddl(&format!("{}(A;;GA;;;{me})", sddl(&[]))).unwrap();
        let pipe = instance_ex(&name, &sd, true, true).unwrap();
        let app = client::connect_to(&name, &|_: &str| true).unwrap();
        let (event, stop) = (manual_event().unwrap(), manual_event().unwrap());
        let mut ov = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };
        // SAFETY: `pipe` is the open instance made above, and `ov` a local that outlives the connect, which a client
        // already there ends at once.
        let connected = unsafe { ConnectNamedPipe(pipe.raw(), Some(&raw mut ov)) };
        assert!(
            matches!(&connected, Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult()),
            "{connected:?}"
        );
        // About 200 bytes, one every 10 ms or more: two seconds or more for the whole.
        let mut frame = Vec::new();
        let list = Request::List {
            path: "x".repeat(180),
            wide: None,
            wtf8: false,
        };
        proto::write_request(&mut frame, &list).unwrap();
        let whole = frame.len();
        let sender = thread::spawn(move || {
            for byte in frame {
                if PipeIo(&app).write_all(&[byte]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        });

        let mut io = OverlappedPipe {
            pipe: &pipe,
            event: &event,
            stop: &stop,
            read_deadline: Instant::now() + Duration::from_secs(1),
            write_timeout: WRITE_TIMEOUT,
        };
        let started = Instant::now();
        let mut arrived = 0;
        let ended = loop {
            match io.read(&mut [0; 256]) {
                Ok(0) => break Ok(()),
                Ok(n) => arrived += n,
                Err(e) => break Err(e),
            }
        };
        assert!(
            matches!(&ended, Err(e) if e.kind() == io::ErrorKind::TimedOut),
            "{ended:?}"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(800),
            "{:?}",
            started.elapsed()
        );
        // Bytes kept coming, and the deadline still came before the whole of it.
        assert!(arrived > 10 && arrived < whole, "{arrived} of {whole} bytes");
        thread::sleep(Duration::from_millis(50));
        let late = io.read(&mut [0; 16]);
        assert!(
            matches!(&late, Err(e) if e.kind() == io::ErrorKind::TimedOut),
            "{late:?}"
        );
        drop(pipe);
        sender.join().unwrap();
    }

    /// The service answering over a pipe of its own (named for `tag`): `sample`'s drive, with a little history.
    fn serve_sample(tag: &str) -> (String, Server) {
        let name = test_pipe(tag);
        let me = win::current_user_sid().unwrap();
        // This test serves the pipe as itself, so it needs the instance-creating right the service has.
        let dacl = format!("{}(A;;GA;;;{me})", sddl(&[]));
        let engine = Engine::with_tree('T', sample());
        // From the journal: report.pdf was draft.pdf a moment ago, and old.txt was deleted.
        let record = |ms: i64, file: u32, reason: u32, attrs: u32, name: &str| UsnRecord {
            usn: ms,
            file: make_ref(file, 1),
            parent: make_ref(21, 1),
            time: ms * 10_000 + 116_444_736_000_000_000,
            reason,
            attrs,
            name: name.into(),
        };
        engine.feed_history(&[
            record(1_000, 22, REASON_RENAME_OLD_NAME, 0x20, "draft.pdf"),
            record(1_001, 22, REASON_RENAME_NEW_NAME | REASON_CLOSE, 0x20, "report.pdf"),
            record(2_000, 30, REASON_FILE_DELETE | REASON_CLOSE, 0x20, "old.txt"),
        ]);
        let server = serve_on(&name, engine, &dacl, None).unwrap();
        (name, server)
    }

    /// The unprotected name is tried only when the protected one can't be served.
    #[test]
    fn serves_on_the_unprotected_name_only_when_the_protected_one_cant_be() {
        let (protected, unprotected) = (test_pipe("protected"), test_pipe("unprotected"));
        let engine = Engine::with_tree('T', sample());
        let me = win::current_user_sid().unwrap();
        let dacl = format!("{}(A;;GA;;;{me})", sddl(&[]));
        let trust = |_: &str| true;
        // Something else holds the protected name, so the unprotected one is served.
        let held = win::TestPipe::create(&protected).unwrap();
        let server = serve_names(engine.clone(), &protected, &unprotected, &dacl, None).unwrap();
        drop(held);
        assert!(client::connect_to(&unprotected, &trust).is_ok());
        assert!(client::connect_to(&protected, &trust).is_err());
        server.stop();
        // With the protected name free, it is served there.
        let server = serve_names(engine.clone(), &protected, &unprotected, &dacl, None).unwrap();
        assert!(client::connect_to(&protected, &trust).is_ok());
        server.stop();
    }

    /// The thread that serves the pipe shows its name in a dump or a debugger.
    #[test]
    fn the_listener_thread_is_named() {
        let (_, server) = serve_sample("named");
        let name = server
            .thread
            .as_ref()
            .and_then(|thread| thread.thread().name())
            .map(str::to_string);
        server.stop();
        assert_eq!(name.as_deref(), Some("pipe-listener"));
    }

    #[test]
    fn answers_status_and_a_search_over_a_real_pipe() {
        let (name, server) = serve_sample("answers");
        // The app refuses a server that isn't SYSTEM or administrators: a test run isn't.
        if !win::is_elevated() {
            assert!(matches!(
                client::connect_to(&name, &client::trusted),
                Err(Error::Untrusted(_))
            ));
        }
        let trust = |_: &str| true;

        let status = client::status_on(client::connect_to(&name, &trust).unwrap()).unwrap();
        assert_eq!(status.volumes.len(), 1);
        assert_eq!(
            (
                status.volumes[0].volume.as_str(),
                status.volumes[0].state.as_str(),
                status.volumes[0].files
            ),
            ("T:", "ready", 2)
        );

        let request = SearchRequest {
            query: "pdf".into(),
            roots: vec![r"T:\".into(), r"Z:\Elsewhere".into()],
            hidden: false,
            exclude: vec![],
            max_results: None,
            matching: SearchMatching::default(),
            answer: SearchAnswer::default(),
        };
        let (mut plan, mut hits, mut done) = (None, Vec::new(), None);
        client::search_on(client::connect_to(&name, &trust).unwrap(), &request, |event| {
            match event {
                Event::Plan { indexed, skipped } => plan = Some((indexed, skipped)),
                Event::Hits(batch) => hits.extend(batch),
                Event::Done { count, limited, .. } => done = Some((count, limited)),
            }
            true
        })
        .unwrap();
        assert_eq!(
            plan,
            Some((vec![r"T:\".to_string()], vec![r"Z:\Elsewhere".to_string()]))
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(
            (hits[0].path.as_str(), hits[0].size, hits[0].dir, hits[0].modified),
            (r"T:\Users\me\report.pdf", 1000, false, 1_655_526_400_000)
        );
        assert_eq!(done, Some((1, false)));
        server.stop();
    }

    #[test]
    fn answers_close_matches_and_ranked_searches_over_a_real_pipe() {
        let (name, server) = serve_sample("close");
        let trust = |_: &str| true;
        // A typo: nothing as typed, so close matches when asked for, said to be so.
        let search = |query: &str, fuzzy, rank| {
            let request = SearchRequest {
                query: query.into(),
                roots: vec![r"T:\".into()],
                hidden: false,
                exclude: vec![],
                max_results: None,
                matching: SearchMatching { fuzzy, rank },
                answer: SearchAnswer::default(),
            };
            let (mut paths, mut done) = (Vec::new(), None);
            client::search_on(client::connect_to(&name, &trust).unwrap(), &request, |event| {
                match event {
                    Event::Hits(batch) => paths.extend(batch.into_iter().map(|h| h.path)),
                    Event::Done { count, fuzzy, .. } => done = Some((count, fuzzy)),
                    Event::Plan { .. } => {}
                }
                true
            })
            .unwrap();
            (paths, done)
        };
        assert_eq!(search("reprot", false, false), (vec![], Some((0, false))));
        assert_eq!(
            search("reprot", true, false),
            (vec![r"T:\Users\me\report.pdf".to_string()], Some((1, true)))
        );
        assert_eq!(
            search("report", true, false),
            (vec![r"T:\Users\me\report.pdf".to_string()], Some((1, false))),
            "as typed first"
        );
        assert_eq!(search("zzzzzz", true, false), (vec![], Some((0, true))));
        // Ranked: the best of every drive's matches, best first, close matches too.
        assert_eq!(
            search("report", false, true),
            (vec![r"T:\Users\me\report.pdf".to_string()], Some((1, false)))
        );
        assert_eq!(
            search("reprot", true, true),
            (vec![r"T:\Users\me\report.pdf".to_string()], Some((1, true)))
        );
        assert_eq!(
            search("*", false, true).0,
            [
                r"T:\Users",
                r"T:\Users\me",
                r"T:\Users\me\notes.txt",
                r"T:\Users\me\report.pdf"
            ],
            "the shorter path first, among names as good"
        );
        server.stop();
    }

    #[test]
    fn answers_sizes_over_a_real_pipe() {
        let (name, server) = serve_sample("sizes");
        let trust = |_: &str| true;
        let sizes = client::sizes_on(client::connect_to(&name, &trust).unwrap(), r"t:\users", false).unwrap();
        assert_eq!((sizes.total, sizes.sizes), (1024, vec![("me".to_string(), 1024)]));
        assert_eq!((sizes.files, sizes.folders), (None, None), "counted only when asked");
        let counted = client::sizes_on(client::connect_to(&name, &trust).unwrap(), r"t:\users", true).unwrap();
        assert_eq!(
            (counted.total, counted.files, counted.folders),
            (1024, Some(2), Some(1))
        );
        assert!(matches!(
            client::sizes_on(client::connect_to(&name, &trust).unwrap(), r"T:\Nowhere", true),
            Err(Error::Service(_))
        ));
        server.stop();
    }

    /// `sample` with T:\Users\me\Fo?lder\Fi?le.txt (each ? another unpaired surrogate) from parsed records, kept
    /// through a snapshot, and the UTF-16 units of the two names.
    fn sample_with_odd_names() -> (Tree, Vec<u16>, Vec<u16>) {
        use crate::record::{self, NAMESPACE_WIN32, tests::RecordBuilder};
        use crate::snapshot::{self, Meta};
        const IN_USE: u16 = 1;
        const DIRECTORY: u16 = 2;
        let odd = |text: &str, surrogate: u16| {
            let mut units: Vec<u16> = text.encode_utf16().collect();
            units.insert(2, surrogate);
            units
        };
        let (folder, file) = (odd("Folder", 0xD800), odd("File.txt", 0xDC00));
        let parsed = |dir: bool, parent: u32, units: &[u16]| {
            let mut built = RecordBuilder::new(1024, 1, if dir { IN_USE | DIRECTORY } else { IN_USE }, 0);
            built.std_info(133_000_000_000_000_000, if dir { 0x10 } else { 0x20 });
            built.file_name_units(make_ref(parent, 1), NAMESPACE_WIN32, units);
            if !dir {
                built.data(b"hello");
            }
            let parsed = record::parse(&mut built.build(), true).unwrap();
            RecordState {
                seq: parsed.seq,
                dir: parsed.dir,
                attrs: parsed.attrs,
                modified: parsed.modified.unwrap_or(0),
                size: parsed.size.unwrap_or(0),
                names: parsed.names.into_iter().map(|n| (n.parent, n.name)).collect(),
                ..Default::default()
            }
        };
        let mut tree = sample();
        tree.set_record(24, &parsed(true, 21, &folder));
        tree.set_record(25, &parsed(false, 24, &file));
        let saved = std::env::temp_dir().join(format!("glint-index-pipe-wtf8-{}.idx", std::process::id()));
        crate::remove_test_files(&saved);
        let meta = Meta {
            volume_serial: 1,
            journal_id: 1,
            next_usn: 1,
            saved_at: 1,
            lossy_names: false,
        };
        snapshot::save(&saved, &tree, &meta).unwrap();
        let (tree, loaded) = snapshot::load(&saved).unwrap();
        crate::remove_test_files(&saved);
        assert!(!loaded.lossy_names);
        (tree, folder, file)
    }

    /// A `$FILE_NAME` with an unpaired surrogate goes through the record parser, the index, a snapshot, the pipe
    /// and the client as it is. An app that doesn't ask for WTF-8 gets it with U+FFFD, as before.
    #[test]
    fn a_name_that_isnt_valid_unicode_reaches_the_app_as_the_disk_has_it() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use std::path::PathBuf;
        let (tree, folder, file) = sample_with_odd_names();
        let name = test_pipe("wtf8");
        let me = win::current_user_sid().unwrap();
        let server = serve_on(
            &name,
            Engine::with_tree('T', tree),
            &format!("{}(A;;GA;;;{me})", sddl(&[])),
            None,
        )
        .unwrap();
        let trust = |_: &str| true;
        let connect = || client::connect_to(&name, &trust).unwrap();
        let below_me = |parts: &[&[u16]]| {
            let mut units: Vec<u16> = r"T:\Users\me".encode_utf16().collect();
            for part in parts {
                units.push(u16::from(b'\\'));
                units.extend_from_slice(part);
            }
            PathBuf::from(OsString::from_wide(&units))
        };
        let (in_folder, the_file) = (below_me(&[&folder]), below_me(&[&folder, &file]));

        let request = SearchRequest {
            query: "le.txt".into(),
            roots: vec![r"T:\".into()],
            hidden: false,
            exclude: vec![],
            max_results: None,
            matching: SearchMatching::default(),
            answer: SearchAnswer::default(),
        };
        let mut found = Vec::new();
        client::search_paths_on_until(connect(), &request, &client::Cancel::default(), |event| {
            if let client::EventOf::Hits(hits) = event {
                found.extend(hits.into_iter().map(|h| h.path));
            }
            true
        })
        .unwrap();
        assert_eq!(found, std::slice::from_ref(&the_file));
        let mut texts = Vec::new();
        client::search_on(connect(), &request, |event| {
            if let Event::Hits(hits) = event {
                texts.extend(hits.into_iter().map(|h| h.path));
            }
            true
        })
        .unwrap();
        assert_eq!(texts, ["T:\\Users\\me\\Fo\u{FFFD}lder\\Fi\u{FFFD}le.txt"]);

        // The folder named as the disk has it: its listing, its sizes, and a map of what is in it.
        let listed: Vec<PathBuf> = client::list_paths_on(connect(), &in_folder)
            .unwrap()
            .into_iter()
            .map(|h| h.path)
            .collect();
        assert_eq!(listed, [the_file]);
        let sizes = client::sizes_of_on(connect(), &in_folder, true).unwrap();
        assert_eq!((sizes.total, sizes.files), (5, Some(1)));
        let usage = UsageRequest {
            path: r"T:\Users\me".into(),
            depth: 2,
            max_items: 100,
            since: None,
            on_disk: false,
        };
        let names: Vec<OsString> = client::usage_names_on(connect(), &usage)
            .unwrap()
            .nodes
            .into_iter()
            .map(|n| n.name)
            .collect();
        assert!(
            names.contains(&OsString::from_wide(&folder)) && names.contains(&OsString::from_wide(&file)),
            "{names:?}"
        );
        server.stop();
    }

    #[test]
    fn answers_disk_usage_maps_over_a_real_pipe() {
        let (name, server) = serve_sample("usage");
        let trust = |_: &str| true;

        let map = |path: &str, depth, since| {
            client::usage_on(
                client::connect_to(&name, &trust).unwrap(),
                &UsageRequest {
                    path: path.into(),
                    depth,
                    max_items: 100,
                    since,
                    on_disk: false,
                },
            )
        };
        let found = map(r"t:\users", 2, None).unwrap();
        let (nodes, summary) = (&found.nodes, &found.summary);
        let shape: Vec<_> = nodes
            .iter()
            .map(|n| (n.parent, n.name.as_str(), n.dir, n.size))
            .collect();
        assert_eq!(
            shape,
            [
                (NO_PARENT, "Users", true, 1024),
                (0, "me", true, 1024),
                (1, "report.pdf", false, 1000),
                (1, "notes.txt", false, 24)
            ]
        );
        assert_eq!((nodes[2].modified, nodes[2].attrs), (1_655_526_400_000, 0x20));
        assert_eq!(
            (summary.path.as_str(), summary.total, summary.items, summary.limited),
            (r"t:\users", 1024, 4, false)
        );
        assert_eq!((found.previous.as_ref(), summary.growth), (None, None));
        // What each item held at the mark comes along when asked for: the folders as big, report.pdf
        // written since.
        let grew = map(r"t:\users", 2, Some(0)).unwrap();
        assert_eq!(grew.previous, Some(vec![1024, 1024, proto::WRITTEN, 24]));
        assert_eq!(
            grew.summary
                .growth
                .map(|g| (g.since, g.oldest, g.drive_then, g.drive_now)),
            Some((1_000, 1_000, 1024, 1024))
        );
        // What is taken up on the disk isn't read here: the app is told to ask again.
        let by_disk = UsageRequest {
            path: r"t:\users".into(),
            depth: 2,
            max_items: 100,
            since: Some(0),
            on_disk: true,
        };
        let reading = client::usage_on(client::connect_to(&name, &trust).unwrap(), &by_disk).unwrap();
        assert_eq!(reading.summary.on_disk, Some(proto::OnDisk::Reading));
        assert!(reading.nodes.is_empty() && reading.summary.growth.is_none());
        assert_eq!(
            map(r"T:\", 1, None)
                .unwrap()
                .nodes
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            ["", "Users"]
        );
        assert!(matches!(
            map(r"T:\Users\me\report.pdf", 2, None),
            Err(Error::Service(_))
        ));
        assert!(matches!(map(r"Z:\", 2, None), Err(Error::Service(_))));
        server.stop();
    }

    #[test]
    fn lists_folders_over_a_real_pipe() {
        let (name, server) = serve_sample("list");
        let trust = |_: &str| true;

        let list = |path: &str| {
            let hits = client::list_on(client::connect_to(&name, &trust).unwrap(), path)?;
            let mut items: Vec<_> = hits.into_iter().map(|h| (h.path, h.dir, h.size, h.modified)).collect();
            items.sort();
            Ok::<_, Error>(items)
        };
        assert_eq!(
            list(r"t:\users\me").unwrap(),
            [
                (r"T:\Users\me\notes.txt".to_string(), false, 24, 0),
                (r"T:\Users\me\report.pdf".to_string(), false, 1000, 1_655_526_400_000)
            ]
        );
        assert_eq!(list(r"T:\").unwrap(), [(r"T:\Users".to_string(), true, 1024, 0)]);
        assert!(matches!(list(r"T:\Nowhere"), Err(Error::Service(_))));
        server.stop();
    }

    #[test]
    fn answers_history_and_closes_on_a_request_it_does_not_know_over_a_real_pipe() {
        let (name, server) = serve_sample("history");
        let trust = |_: &str| true;

        // What was renamed, moved and deleted: newest first, with where it is now.
        let history = |query: &str, since| {
            client::history_on(
                client::connect_to(&name, &trust).unwrap(),
                &HistoryRequest {
                    query: query.into(),
                    since,
                    max: 10,
                },
            )
            .unwrap()
        };
        let found = history("", 0);
        let told: Vec<_> = found
            .events
            .iter()
            .map(|e| (e.kind, e.path.as_str(), e.to.as_deref(), e.now.as_deref()))
            .collect();
        assert_eq!(
            told,
            [
                (Kind::Deleted, r"T:\Users\me\old.txt", None, None),
                (
                    Kind::Renamed,
                    r"T:\Users\me\draft.pdf",
                    Some(r"T:\Users\me\report.pdf"),
                    Some(r"T:\Users\me\report.pdf")
                ),
            ]
        );
        assert_eq!((found.limited, found.oldest), (false, 1_001));
        assert_eq!(history("DRAFT", 0).events.len(), 1);
        assert_eq!(history("", 1_500).events.len(), 1);
        // A request the service doesn't know (as List is to one from before it) gets the pipe closed,
        // with no answer: the app takes that as an error, and does without.
        let pipe = client::connect_to(&name, &trust).unwrap();
        let mut io = PipeIo(&pipe);
        let unknown = br#"{"op":"listAll"}"#;
        io.write_all(&u32::try_from(unknown.len()).unwrap().to_le_bytes())
            .unwrap();
        io.write_all(unknown).unwrap();
        assert!(proto::read_frame(&mut io, proto::MAX_FRAME).unwrap().is_none());
        server.stop();
    }

    #[test]
    fn refuses_users_it_wasnt_told_about() {
        if win::is_elevated() {
            return; // administrators are always let in
        }
        let name = test_pipe("refuses");
        let server = serve_on(&name, Engine::with_tree('T', sample()), &sddl(&[]), None).unwrap();
        assert!(matches!(
            client::connect_to(&name, &|_: &str| true),
            Err(Error::NoAccess)
        ));
        server.stop();
    }

    #[test]
    fn takes_an_update_signed_with_the_key_over_a_real_pipe() {
        use crate::update::tests::{EXE, KEY, SIGNED};
        use std::path::Path;
        use std::sync::Mutex;
        static STARTED: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
        let me = win::current_user_sid().unwrap();
        let dacl = format!("{}(A;;GA;;;{me})", sddl(&[]));
        let trust = |_: &str| true;
        let dir = std::env::temp_dir().join(format!("glint-index-pipe-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let installed = dir.join(Names::CURRENT.exe);
        std::fs::write(&installed, b"the running one").unwrap();

        // A console run (no updater) says it can't; a service from before would close the pipe instead.
        let name = test_pipe("no-update");
        let server = serve_on(&name, Engine::with_tree('T', sample()), &dacl, None).unwrap();
        let said = client::update_on(client::connect_to(&name, &trust).unwrap(), EXE, SIGNED);
        assert!(
            matches!(&said, Err(Error::Service(m)) if m.contains("doesn't update itself")),
            "{said:?}"
        );
        server.stop();

        let finisher: fn(&Path) -> io::Result<()> = |exe| {
            STARTED.lock().unwrap().push(exe.to_path_buf());
            Ok(())
        };
        let updater = Arc::new(Updater::for_test(KEY, dir.clone(), finisher));
        let name = test_pipe("update");
        let server = serve_on(&name, Engine::with_tree('T', sample()), &dacl, Some(updater.clone())).unwrap();
        // Bytes that aren't what was signed: refused, nothing changed, still running.
        let said = client::update_on(client::connect_to(&name, &trust).unwrap(), b"MZ something else", SIGNED);
        assert!(
            matches!(&said, Err(Error::Service(m)) if m.contains("doesn't hold")),
            "{said:?}"
        );
        assert_eq!(std::fs::read(&installed).unwrap(), b"the running one");
        assert!(!updater.stop.is_set());
        // What was signed: in place, finish-update started from it, and the service stopping.
        let said = client::update_on(client::connect_to(&name, &trust).unwrap(), EXE, SIGNED);
        assert_eq!(said.unwrap(), Some("999.0.0".to_string()));
        assert_eq!(std::fs::read(&installed).unwrap(), EXE);
        assert_eq!(*STARTED.lock().unwrap(), std::slice::from_ref(&installed));
        // The service stops only once its answer is out, so the answer can arrive first.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !updater.stop.is_set() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(updater.stop.is_set());
        // One at a time.
        let said = client::update_on(client::connect_to(&name, &trust).unwrap(), EXE, SIGNED);
        assert!(
            matches!(&said, Err(Error::Service(m)) if m.contains("already under way")),
            "{said:?}"
        );
        server.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn users_can_talk_but_never_serve() {
        assert_eq!(USER_ACCESS & 0x4, 0);
        assert_eq!(USER_ACCESS, 0x0012_019B);
        let sddl = sddl(&["S-1-5-21-1-2-3-1001".into(), "S-1-5-21)(A;;GA;;;WD".into()]);
        assert_eq!(sddl, "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12019b;;;S-1-5-21-1-2-3-1001)");
        assert!(SecurityDescriptor::from_sddl(&sddl).is_ok());
    }

    #[test]
    fn reuses_one_connection_across_requests_and_stops_cleanly_while_idle() {
        let name = test_pipe("persistent");
        let me = win::current_user_sid().unwrap();
        let dacl = format!("{}(A;;GA;;;{me})", sddl(&[]));
        let server = serve_on(&name, Engine::with_tree('T', sample()), &dacl, None).unwrap();
        let pipe = client::connect_to(&name, &|_: &str| true).unwrap();

        // Multiple heterogeneous requests (including a service-level error) over one handle.
        let status = client::status_ref(&pipe).unwrap();
        assert_eq!(status.volumes.len(), 1);

        let sizes = client::sizes_ref(&pipe, r"T:\Users", true).unwrap();
        assert_eq!((sizes.total, sizes.files, sizes.folders), (1024, Some(2), Some(1)));

        assert!(matches!(
            client::sizes_ref(&pipe, r"T:\Missing", false),
            Err(Error::Service(_))
        ));

        let hits = client::list_ref(&pipe, r"T:\Users\me").unwrap();
        assert_eq!(hits.len(), 2);

        let marks = client::marks_in_ref(&pipe, r"T:\Users\me").unwrap();
        assert_eq!(marks, Vec::<proto::MarkedChild>::new());

        let again = client::status_ref(&pipe).unwrap();
        assert_eq!(again.volumes[0].files, 2);

        // Server::stop wakes the idle keepalive worker immediately even while the client handle stays open.
        let started = Instant::now();
        server.stop();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "stop should not wait on keepalive timeout"
        );
        drop(pipe);
    }

    #[test]
    fn a_panic_ends_only_its_own_connection() {
        // This name lies outside the index's names, so listing its folder panics.
        let mut tree = sample();
        let link = tree.recs[21].first_link;
        tree.links[link as usize].name = u32::MAX;
        let name = test_pipe("panic");
        let me = win::current_user_sid().unwrap();
        let dacl = format!("{}(A;;GA;;;{me})", sddl(&[]));
        let server = serve_on(&name, Engine::with_tree('T', tree), &dacl, None).unwrap();
        let connect = || client::connect_to(&name, &|_: &str| true).unwrap();
        // One more than the server answers at once, so a panic that kept its place would show.
        for _ in 0..=MAX_CLIENTS {
            let listed = client::list_on(connect(), r"T:\Users\me");
            assert!(matches!(listed, Err(Error::Io(_))), "{listed:?}");
        }
        assert_eq!(client::status_on(connect()).unwrap().volumes.len(), 1);

        let (stopped, stops) = std::sync::mpsc::channel();
        thread::spawn(move || {
            server.stop();
            let _ = stopped.send(());
        });
        stops
            .recv_timeout(Duration::from_secs(10))
            .expect("the server stops after a panic");
    }
}
