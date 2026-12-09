//! A search that passes its events to the caller as they arrive and can be ended from another thread.

use super::watched::{STALL_LIMIT, Watched};
use super::{Decode, Error, ask, connect, message, unexpected};
use crate::proto::{self, FRAME_HITS, Hit, HitOf, MAX_FRAME, Message, Request, SearchRequest};
use crate::win::{self, Handle};
use std::io;
use std::path::PathBuf;
use std::sync::PoisonError;

/// What a search answers, in order, its hits' paths text ([`Event`]) or as the disk has them ([`PathEvent`]).
#[derive(Debug)]
pub enum EventOf<H> {
    /// The roots the index answers for, and those it doesn't, which must be searched another way.
    Plan {
        /// The roots the index answers for.
        indexed: Vec<String>,
        /// The roots it doesn't answer for.
        skipped: Vec<String>,
    },
    /// The next hits, in the order the service sent them.
    Hits(Vec<H>),
    /// The search is complete.
    Done {
        /// How many matches were found, up to the request's `max_results`.
        count: u64,
        /// Whether more matched than `max_results`.
        limited: bool,
        /// The service's own time, in ms.
        elapsed: f64,
        /// Whether nothing matched as typed and the hits are close matches.
        fuzzy: bool,
    },
}

/// A search's events with each path as text, with U+FFFD for each unpaired surrogate.
pub type Event = EventOf<Hit>;

/// A search's events with each path as the disk has it, unpaired surrogates included.
pub type PathEvent = EventOf<HitOf<PathBuf>>;

/// Runs a search and passes each event to `on` as it arrives. `on` returns false to stop listening, which
/// closes the pipe and so stops the service's work too.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn search(request: &SearchRequest, on: impl FnMut(Event) -> bool) -> Result<(), Error> {
    search_on(connect()?, request, on)
}

/// [`search`], which another thread can end at once with [`Cancel::cancel`], for example on a newer key press.
/// The pending read is cancelled and the pipe closed, so the service (from 0.12) stops scanning. An older
/// service finds the pipe closed at its next write. Ending a search this way is not an error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`). Ending the search with `cancel` is not an error. A service that stops answering for
/// `STALL_LIMIT` is one (`Io` of kind `TimedOut`).
pub fn search_until(request: &SearchRequest, cancel: &Cancel, on: impl FnMut(Event) -> bool) -> Result<(), Error> {
    if cancel.is_cancelled() {
        return Ok(());
    }
    search_on_until(connect()?, request, cancel, on)
}

/// [`search`], with each hit's path as the disk has it, unpaired surrogates included. A service from before sends
/// each path with U+FFFD for each unpaired surrogate, and it comes as sent.
///
/// # Errors
///
/// As `search`.
pub fn search_paths(request: &SearchRequest, on: impl FnMut(PathEvent) -> bool) -> Result<(), Error> {
    search_paths_on_until(connect()?, request, &Cancel::default(), on)
}

/// [`search_until`], with each hit's path as `search_paths` gives it.
///
/// # Errors
///
/// As `search_until`.
pub fn search_paths_until(
    request: &SearchRequest,
    cancel: &Cancel,
    on: impl FnMut(PathEvent) -> bool,
) -> Result<(), Error> {
    if cancel.is_cancelled() {
        return Ok(());
    }
    search_paths_on_until(connect()?, request, cancel, on)
}

/// Ends a [`search_until`] from another thread.
#[derive(Debug, Default)]
pub struct Cancel(pub(super) std::sync::Mutex<CancelState>);

#[derive(Debug, Default)]
pub(super) struct CancelState {
    cancelled: bool,
    /// The thread waiting for the service's answer, while it waits.
    pub(super) reader: Option<Handle>,
}

impl Cancel {
    /// Marks the search ended and cancels the read its thread waits in. A read about to begin isn't caught, and
    /// the search then ends at the service's next answer, as `on` returning false would end it.
    pub fn cancel(&self) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.cancelled = true;
        if let Some(reader) = &state.reader {
            // The lock keeps the handle open during the call.
            win::cancel_synchronous_io(reader);
        }
    }

    /// Whether [`cancel`](Self::cancel) was called.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).cancelled
    }

    /// Registers this thread as waiting for answers until the guard is dropped. `None` if the search already ended.
    fn reading(&self) -> Option<Reading<'_>> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.cancelled {
            return None;
        }
        state.reader = win::open_current_thread().ok();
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
    on: impl FnMut(Event) -> bool,
) -> Result<(), Error> {
    search_on_until_as(pipe, request, false, proto::decode_hits, cancel, on)
}

/// `search_paths_until`, on a pipe it takes.
///
/// # Errors
///
/// As `search_on_until`.
pub(crate) fn search_paths_on_until(
    pipe: Handle,
    request: &SearchRequest,
    cancel: &Cancel,
    on: impl FnMut(PathEvent) -> bool,
) -> Result<(), Error> {
    search_on_until_as(pipe, request, true, proto::decode_path_hits, cancel, on)
}

/// `search_on_until`, asking for the paths in WTF-8 with `wtf8` and reading each frame of hits with `decode`.
///
/// # Errors
///
/// As `search_on_until`.
fn search_on_until_as<H>(
    pipe: Handle,
    request: &SearchRequest,
    wtf8: bool,
    decode: Decode<H>,
    cancel: &Cancel,
    mut on: impl FnMut(EventOf<H>) -> bool,
) -> Result<(), Error> {
    let pipe = ask(
        pipe,
        &Request::Search {
            search: request.clone(),
            wtf8,
        },
    )?;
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
            EventOf::Hits(decode(&payload)?)
        } else {
            match message(kind, &payload)? {
                Message::Plan { indexed, skipped } => EventOf::Plan { indexed, skipped },
                Message::Done {
                    count,
                    limited,
                    elapsed,
                    fuzzy,
                } => EventOf::Done {
                    count,
                    limited,
                    elapsed,
                    fuzzy,
                },
                _ => return Err(unexpected()),
            }
        };
        let done = matches!(event, EventOf::Done { .. });
        if !on(event) || done {
            return Ok(());
        }
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "the instant search service closed the connection",
    )))
}
