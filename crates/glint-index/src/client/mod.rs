//! The app's end of the pipe. It checks that the service is running and is genuine, sends requests, and turns
//! the service on or off by running the service executable elevated behind the UAC prompt.

#![forbid(unsafe_code)]

mod elevated;
mod pool;
mod search;
mod watched;

use crate::Names;
use crate::proto::{
    self, DecodeError, FRAME_GROWTH, FRAME_HITS, FRAME_JSON, FRAME_USAGE, HistoryAnswer, HistoryRequest, Hit, HitOf,
    MAX_FRAME, Message, Request, Sizes, Status, UsageMap, UsageMapOf, UsageNodeOf, UsageRequest,
};
use crate::win::{self, Handle};
pub(crate) use elevated::run_elevated;
pub use elevated::{ElevatedError, TurnedOnBy, disable, enable, installed, is_portable_copies};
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

/// Why a request to the service failed.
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
    /// The pipe failed, timed out, or carried an answer that isn't the protocol's.
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<DecodeError> for Error {
    fn from(e: DecodeError) -> Self {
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
/// As [`connect_naming`].
pub(crate) fn connect() -> Result<Handle, Error> {
    connect_naming().map(|(pipe, _)| pipe)
}

/// Opens the pipe of the service that runs, and says which names it goes by: the current names are tried first, then
/// the former ones (a service from before it moved to them, which can then be offered the update that moves it).
///
/// # Errors
///
/// `NotRunning` when none of the pipes exists, and for the first that does: `NoAccess` when this user may not open
/// it, `Untrusted` when the system doesn't own it, and `Io` when it can't be opened or its owner read, or when it stays
/// busy.
fn connect_naming() -> Result<(Handle, &'static Names), Error> {
    for names in Names::ALL {
        for pipe in names.pipes {
            match connect_to(pipe, &trusted) {
                Err(Error::NotRunning) => {}
                other => return other.map(|handle| (handle, names)),
            }
        }
    }
    Err(Error::NotRunning)
}

/// The names the running service goes by, which decide the signature it takes an update with ([`Names::signature`]).
///
/// # Errors
///
/// `NotRunning` when no service answers under either names, and for the first of their pipes that exists: `NoAccess`
/// when this user may not open it, `Untrusted` when the system doesn't own it, and `Io` when it can't be opened or its
/// owner read, or when it stays busy.
pub fn answering() -> Result<&'static Names, Error> {
    connect_naming().map(|(_, names)| names)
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
                let owner = win::owner_of(handle.raw()).map_err(Error::Io)?;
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

/// Declares that this copy of Glint, which is installed and isn't the Microsoft Store's, uses the service, so it stays
/// when the Store copy that installed it is removed, or the portable copies. Answers the status, as `status` does.
/// `None` from an older service, which closes the pipe without a reply, where `reply` would report it as not running.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn claim() -> Result<Option<Status>, Error> {
    introduce(&Request::Claim)
}

/// Declares that the portable copy of Glint whose program is `program` uses the service, which stays for it when it
/// goes with such copies. The rest is as for `claim`.
///
/// # Errors
///
/// As `claim`.
pub fn use_as_portable(program: &str) -> Result<Option<Status>, Error> {
    introduce(&Request::Portable {
        program: program.to_owned(),
    })
}

/// Sends `Claim` or `Portable`, which are answered with the status, and by an older service not at all.
///
/// # Errors
///
/// As `claim`.
fn introduce(request: &Request) -> Result<Option<Status>, Error> {
    let pipe = ask(connect()?, request)?;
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

/// `sizes_of`, with what the folder and each folder in it take up on the disk (`Sizes::on_disk`). An older service
/// answers without it.
///
/// # Errors
///
/// As `sizes`.
pub fn sizes_and_disk_of(folder: &Path) -> Result<Sizes, Error> {
    let (path, wide) = folder_named(folder);
    let request = Request::Sizes {
        path,
        count: false,
        on_disk: true,
        wide,
    };
    call_pooled(|pipe| ask_sizes(pipe, &request))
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
            on_disk: false,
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
    let request = Request::Sizes {
        path,
        count,
        on_disk: false,
        wide,
    };
    ask_sizes(pipe, &request)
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
#[expect(
    clippy::disallowed_methods,
    reason = "a service from before reads the folder's text, and the units beside it name it whole"
)]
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
/// a comment: of the items a search of every drive with `hidden` and `exclude` finds, as `SearchRequest` has them. A
/// service of 0.23 or before counts every item, and an older one closes the pipe, giving an `Io` error.
///
/// # Errors
///
/// When the service can't be reached (`NotRunning`, `NoAccess` or `Untrusted`), the pipe breaks or its answer can't
/// be read (`Io`: an older service that doesn't know the request closes the pipe), or the service answers with an
/// error (`Service`).
pub fn marks(hidden: bool, exclude: &[String]) -> Result<proto::MarkCounts, Error> {
    call_pooled(|pipe| marks_ref(pipe, hidden, exclude))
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
pub(crate) fn marks_ref(pipe: &Handle, hidden: bool, exclude: &[String]) -> Result<proto::MarkCounts, Error> {
    let request = Request::Marks {
        hidden,
        exclude: exclude.to_vec(),
    };
    match answer_ref(pipe, &request)? {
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
pub(crate) fn marks_on(pipe: &Handle, hidden: bool, exclude: &[String]) -> Result<proto::MarkCounts, Error> {
    marks_ref(pipe, hidden, exclude)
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
    let sent = proto::write_request(&mut io, &request).and_then(|()| io.write_all(exe));
    let hung_up_after = match sent {
        Ok(()) => false,
        Err(e) if hung_up(&e) => true,
        Err(e) => return Err(Error::Io(e)),
    };
    // The service may have refused the request and answered before closing: that answer is still in
    // the pipe, so it is read even when the write hung up.
    match proto::read_frame(&mut io, MAX_FRAME) {
        Ok(None) => Ok(None),
        Ok(Some((kind, payload))) => match message(kind, &payload)? {
            Message::Updating { version } => Ok(Some(version)),
            _ => Err(unexpected()),
        },
        Err(_) if hung_up_after => Ok(None),
        Err(e) => Err(Error::Io(e)),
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
mod tests;
