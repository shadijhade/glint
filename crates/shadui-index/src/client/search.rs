//! A search that passes its events to the caller as they arrive and can be ended from another thread.

use super::watched::{STALL_LIMIT, Watched};
use super::{Error, ask, connect, message, unexpected};
use crate::proto::{self, FRAME_HITS, Hit, MAX_FRAME, Message, Request, SearchRequest};
use crate::win::{self, Handle};
use std::io;
use std::sync::PoisonError;

pub enum Event {
    /// The roots the index answers for, and those it doesn't, which must be searched another way.
    Plan {
        indexed: Vec<String>,
        skipped: Vec<String>,
    },
    Hits(Vec<Hit>),
    /// `elapsed` is the service's own time, in ms.
    /// `fuzzy` means nothing matched as typed and these are close matches.
    Done {
        count: u64,
        limited: bool,
        elapsed: f64,
        fuzzy: bool,
    },
}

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

/// Ends a [`search_until`] from another thread.
#[derive(Default)]
pub struct Cancel(pub(super) std::sync::Mutex<CancelState>);

#[derive(Default)]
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
    mut on: impl FnMut(Event) -> bool,
) -> Result<(), Error> {
    let pipe = ask(
        pipe,
        &Request::Search {
            search: request.clone(),
            wtf8: false,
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
