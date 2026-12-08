//! The app's end of the pipe. It checks that the service is running and is genuine, sends requests, and turns
//! the service on or off by running the service executable elevated behind the UAC prompt.

#![forbid(unsafe_code)]

mod elevated;
mod pool;
mod search;
mod watched;

use crate::proto::{
    self, DecodeError, FRAME_GROWTH, FRAME_HITS, FRAME_JSON, FRAME_USAGE, HistoryAnswer, HistoryRequest, Hit, HitOf,
    MAX_FRAME, Message, Request, Sizes, Status, UsageMap, UsageMapOf, UsageNodeOf, UsageRequest,
};
use crate::win::{self, Handle};
pub(crate) use elevated::run_elevated;
pub use elevated::{ElevatedError, disable, enable, installed};
use pool::{call_pooled, pool_clear};
pub use search::{Cancel, Event, EventOf, PathEvent, search, search_paths, search_paths_until, search_until};
#[cfg(test)]
pub(crate) use search::{search_on, search_on_until, search_paths_on_until};
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use watched::{STALL_LIMIT, UPDATE_STALL_LIMIT, Watched};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{FILE_SHARE_NONE, SECURITY_IDENTIFICATION};

const SYSTEM: &str = "S-1-5-18";
const ADMINISTRATORS: &str = "S-1-5-32-544";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The service isn't running or isn't installed.
    #[error("The instant search service isn't running")]
    NotRunning,
    /// The service runs, but this user may not use it.
    #[error("Instant search was turned on for another user")]
    NoAccess,
    /// Something else answers on the pipe's name. It is never trusted.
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

/// Whether a pipe's owner can be the service, meaning SYSTEM or administrators. A process running as a user
/// could create the pipe's name while the service is stopped and feed the app made-up results.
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
        // Identification level only. The service can see who is asking but can't act as them.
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
            Some(ERROR_PIPE_BUSY) => win::wait_for_pipe(name, 500),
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

/// Sends `request` on the pipe.
///
/// # Errors
///
/// When the request can't be written to the pipe.
fn ask_ref(pipe: &Handle, request: &Request) -> Result<(), Error> {
    proto::write_request(&mut Watched::new(pipe, STALL_LIMIT), request).map_err(Error::Io)
}

/// Sends `request` and returns the pipe to wait for the answer on.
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

/// Reads the items of a binary frame, as `proto::decode_hits` does.
type Decode<T> = fn(&[u8]) -> Result<Vec<T>, DecodeError>;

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

/// Declares that this copy of Glint, which isn't the Microsoft Store's, uses the service, so it stays when the
/// Store copy that installed it is removed. Answers the status, as `status` does. `None` from an older
/// service, which closes the pipe without a reply, where `reply` would report it as not running.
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

/// `sizes`, with the number of files and folders below the folder (`Sizes::files` and `folders`). An older
/// service answers without them.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn sizes_counted(path: &str) -> Result<Sizes, Error> {
    call_pooled(|pipe| sizes_ref(pipe, path, true))
}

/// `sizes`, or `sizes_counted` with `count`, of a folder named as the disk has it, so a folder whose name isn't
/// valid Unicode is found. A service from before goes by the folder's text, with U+FFFD for each unpaired
/// surrogate. The names in the answer are text.
///
/// # Errors
///
/// As `sizes`.
pub fn sizes_of(folder: &Path, count: bool) -> Result<Sizes, Error> {
    call_pooled(|pipe| sizes_of_ref(pipe, folder, count))
}

/// `sizes` (or `sizes_counted`), asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn sizes_ref(pipe: &Handle, path: &str, count: bool) -> Result<Sizes, Error> {
    ask_sizes(
        pipe,
        &Request::Sizes {
            path: path.to_string(),
            count,
            wide: None,
        },
    )
}

/// `sizes_of`, asked on the pipe given.
///
/// # Errors
///
/// As `sizes_ref`.
pub(crate) fn sizes_of_ref(pipe: &Handle, folder: &Path, count: bool) -> Result<Sizes, Error> {
    let (path, wide) = folder_named(folder);
    ask_sizes(pipe, &Request::Sizes { path, count, wide })
}

/// Sends a `Sizes` request and reads its answer.
///
/// # Errors
///
/// As `sizes_ref`.
fn ask_sizes(pipe: &Handle, request: &Request) -> Result<Sizes, Error> {
    ask_ref(pipe, request)?;
    match reply(pipe)? {
        Message::Sizes(sizes) => Ok(sizes),
        _ => Err(unexpected()),
    }
}

/// A folder as a `Sizes` or `List` request names it: its text, which a service from before goes by, and, for a
/// path that isn't valid Unicode, its UTF-16 units, which name it as the disk does.
fn folder_named(folder: &Path) -> (String, Option<Vec<u16>>) {
    let wide = folder
        .to_str()
        .is_none()
        .then(|| folder.as_os_str().encode_wide().collect());
    (folder.to_string_lossy().into_owned(), wide)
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

/// `sizes_of_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// As `sizes_ref`.
#[cfg(test)]
pub(crate) fn sizes_of_on(pipe: Handle, folder: &Path, count: bool) -> Result<Sizes, Error> {
    let answer = sizes_of_ref(&pipe, folder, count);
    drop(pipe);
    answer
}

/// A disk-usage map of a folder (see `UsageRequest`). An older service that doesn't know the request closes
/// the pipe without an answer, which is an error like any other. A service older than growth tracking omits
/// the items' sizes at a mark.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn usage(request: &UsageRequest) -> Result<UsageMap, Error> {
    call_pooled(|pipe| usage_ref(pipe, request))
}

/// `usage`, with each name as the disk has it, unpaired surrogates included. A service from before sends each
/// name with U+FFFD for each unpaired surrogate, and it comes as sent.
///
/// # Errors
///
/// As `usage`.
pub fn usage_names(request: &UsageRequest) -> Result<UsageMapOf<OsString>, Error> {
    call_pooled(|pipe| usage_names_ref(pipe, request))
}

/// `usage`, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn usage_ref(pipe: &Handle, request: &UsageRequest) -> Result<UsageMap, Error> {
    let request = Request::Usage {
        usage: request.clone(),
        wtf8: false,
    };
    ask_usage(pipe, &request, proto::decode_usage)
}

/// `usage_names`, asked on the pipe given.
///
/// # Errors
///
/// As `usage_ref`.
pub(crate) fn usage_names_ref(pipe: &Handle, request: &UsageRequest) -> Result<UsageMapOf<OsString>, Error> {
    let request = Request::Usage {
        usage: request.clone(),
        wtf8: true,
    };
    ask_usage(pipe, &request, proto::decode_usage_names)
}

/// Sends a `Usage` request and reads its answer, the map's frame with `decode`.
///
/// # Errors
///
/// As `usage_ref`.
fn ask_usage<N>(pipe: &Handle, request: &Request, decode: Decode<UsageNodeOf<N>>) -> Result<UsageMapOf<N>, Error> {
    ask_ref(pipe, request)?;
    let mut io = Watched::new(pipe, STALL_LIMIT);
    let (mut nodes, mut previous) = (None, None);
    while let Some((kind, payload)) = proto::read_frame(&mut io, MAX_FRAME).map_err(Error::Io)? {
        match kind {
            FRAME_USAGE => nodes = Some(decode(&payload)?),
            FRAME_GROWTH => previous = Some(proto::decode_growth(&payload)?),
            _ => {
                return match (message(kind, &payload)?, nodes) {
                    (Message::Usage(summary), Some(nodes)) => {
                        // Earlier sizes that don't match the map are unusable.
                        let previous = previous.filter(|p: &Vec<u64>| p.len() == nodes.len());
                        Ok(UsageMapOf {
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

/// `usage_names_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// As `usage_ref`.
#[cfg(test)]
pub(crate) fn usage_names_on(pipe: Handle, request: &UsageRequest) -> Result<UsageMapOf<OsString>, Error> {
    let answer = usage_names_ref(&pipe, request);
    drop(pipe);
    answer
}

/// Everything directly inside a folder that Windows keeps this user out of. An older service that doesn't know
/// the request closes the pipe without an answer, which is an error like any other.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn list(path: &str) -> Result<Vec<Hit>, Error> {
    call_pooled(|pipe| list_ref(pipe, path))
}

/// `list` of a folder named as the disk has it, with each item's path as the disk has it, unpaired surrogates
/// included. A service from before goes by the folder's text and sends each path with U+FFFD for each unpaired
/// surrogate.
///
/// # Errors
///
/// As `list`.
pub fn list_paths(folder: &Path) -> Result<Vec<HitOf<PathBuf>>, Error> {
    call_pooled(|pipe| list_paths_ref(pipe, folder))
}

/// `list`, asked on the pipe given.
///
/// # Errors
///
/// When the pipe breaks or its answer can't be read (`Io`), the service answers with an error (`Service`), or what it
/// answers isn't the reply to this request.
pub(crate) fn list_ref(pipe: &Handle, path: &str) -> Result<Vec<Hit>, Error> {
    let request = Request::List {
        path: path.to_string(),
        wide: None,
        wtf8: false,
    };
    ask_list(pipe, &request, proto::decode_hits)
}

/// `list_paths`, asked on the pipe given.
///
/// # Errors
///
/// As `list_ref`.
pub(crate) fn list_paths_ref(pipe: &Handle, folder: &Path) -> Result<Vec<HitOf<PathBuf>>, Error> {
    let (path, wide) = folder_named(folder);
    ask_list(pipe, &Request::List { path, wide, wtf8: true }, proto::decode_path_hits)
}

/// Sends a `List` request and reads its answer, each frame of hits with `decode`.
///
/// # Errors
///
/// As `list_ref`.
fn ask_list<H>(pipe: &Handle, request: &Request, decode: Decode<H>) -> Result<Vec<H>, Error> {
    ask_ref(pipe, request)?;
    let mut io = Watched::new(pipe, STALL_LIMIT);
    let mut hits = Vec::new();
    while let Some((kind, payload)) = proto::read_frame(&mut io, MAX_FRAME).map_err(Error::Io)? {
        if kind == FRAME_HITS {
            hits.extend(decode(&payload)?);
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

/// `list_paths_ref` on a pipe it takes, which closes after.
///
/// # Errors
///
/// As `list_ref`.
#[cfg(test)]
pub(crate) fn list_paths_on(pipe: Handle, folder: &Path) -> Result<Vec<HitOf<PathBuf>>, Error> {
    let answer = list_paths_ref(&pipe, folder);
    drop(pipe);
    answer
}

/// Renames, moves and deletions on the indexed drives (see `HistoryRequest`). An older service that doesn't
/// know the request closes the pipe without an answer, giving an `Io` error, `UnexpectedEof`.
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

/// Every tag on the indexed drives with its item count, most used first. An older service closes the pipe,
/// giving an `Io` error.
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

/// Every label and tag on the indexed drives with its item count, most used first, and the number of items with
/// a comment. An older service closes the pipe, giving an `Io` error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn marks() -> Result<proto::MarkCounts, Error> {
    call_pooled(marks_ref)
}

/// One request and one answer. A pipe closed without an answer gives `UnexpectedEof`, as for the other requests.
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

/// The marked items directly inside the folder `path`, with their names, labels and tags, and whether each has
/// a comment, never its text. An older service closes the pipe, giving an `Io` error.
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

/// Windows' shadow copies of every volume, newest first, with the times VSS took them. Only an administrator,
/// meaning the service, may ask VSS. An older service closes the pipe, giving an `Io` error.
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

#[cfg(test)]
mod tests {
    use super::elevated::install_args;
    use super::pool::{POOL, pool_put};
    use super::watched::TEST_LIMIT;
    use super::*;
    use crate::pipe::PipeIo;
    use crate::proto::SearchRequest;
    use std::time::{Duration, Instant};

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
        let name = format!(r"\\.\pipe\shadui-index-test-client-{tag}-{}", std::process::id());
        let service = win::TestPipe::create(&name).unwrap();
        let app = connect_to(&name, &|_: &str| true).unwrap();
        (app, service.accept().unwrap())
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
        assert!(matches!(request_on(&service), Request::Search { .. }));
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
        assert!(matches!(request_on(&service), Request::Search { .. }));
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
        assert!(matches!(request_on(&service), Request::Search { .. }));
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
