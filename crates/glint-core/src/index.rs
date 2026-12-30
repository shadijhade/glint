//! Instant search: whether its service runs, and turning it on or off. Both changes run the
//! bundled service executable elevated, so Windows asks for administrator approval each time;
//! nothing runs elevated unless the user turns it on here.
//!
//! A service that a portable copy turned on goes when no portable copy is left (portable.rs in the index
//! crate). The service of an installed Glint is that one's, and a portable copy only asks it ([`can_change`]).

use crate::fsx::{Entry, on_other_computer};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{Manager as _, Window};
use crate::said;
pub use glint_index::client::ElevatedError;
use glint_index::client::{self, TurnedOnBy};
use glint_index::proto::HitOf;
pub use glint_index::proto::{VolumeSource, VolumeState, VolumeStatus};
use glint_model::english;
use glint_model::paths::{into_text, is_network_path, path_key};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use std::{fs, io, thread};

/// Where the instant search service stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndexState {
    /// Running, and answering.
    On,
    /// Not installed: turning it on installs it.
    #[default]
    Off,
    /// Installed but not running: turning it on starts it.
    Stopped,
    /// Turned on for another user of this PC.
    NoAccess,
    /// Something else holds the service's pipe.
    Untrusted,
}

/// What the window shows about instant search.
#[derive(Debug, Default)]
pub struct IndexInfo {
    /// Whether the service runs.
    pub state: IndexState,
    /// The running service's version and this app's, to offer an update when they differ.
    pub version: Option<String>,
    /// This app's version.
    pub app_version: &'static str,
    /// The drives the service indexes, with how far each has come.
    pub volumes: Vec<VolumeStatus>,
    /// Why the service can't be asked, when it can't.
    pub error: Option<String>,
}

/// Whether this copy may turn the service on or off, or update it. A portable one may not when the service is an
/// installed Glint's, which looks after it. Every button that changes the service is there only when this is true.
#[must_use]
pub fn can_change() -> bool {
    !(crate::portable::is_portable() && is_anothers())
}

/// Whether the service on this PC is an installed Glint's, as it was when this was last looked up. The buttons that ask
/// are drawn many times a second.
static ANOTHERS: Mutex<Option<bool>> = Mutex::new(None);

fn is_anothers() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(anothers) = testing::is_anothers() {
        return anothers;
    }
    *ANOTHERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(look_whose)
}

/// Looks up whether a service is there that portable copies didn't turn on.
fn look_whose() -> bool {
    client::installed() && !client::is_portable_copies()
}

/// A portable copy was asked to change an installed Glint's service ([`can_change`]).
#[derive(Debug, thiserror::Error)]
#[error("{}", said(ONLY_ASKS, &[]))]
pub struct OnlyAsks;

/// What a portable copy says where it can't turn instant search on or off.
pub const ONLY_ASKS: &str = english!(
    "The Glint installed on this PC turned instant search on. A portable Glint uses it, but can't start it, update it or turn it off."
);

/// Passes for a copy that may change the service.
///
/// # Errors
///
/// [`OnlyAsks`] in a portable copy, when the service is an installed Glint's.
fn may_change() -> Result<(), OnlyAsks> {
    can_change().then_some(()).ok_or(OnlyAsks)
}

/// Tells the service once which copy of Glint uses it: it removes itself when the copy that turned it on is gone,
/// unless an installed one uses it, and it knows a portable one by its program. Answers the service's status. None when
/// that has been said or needn't be, by the Microsoft Store's copy, and from a service of before, which has nothing to
/// keep.
fn introduced() -> Option<Result<glint_index::proto::Status, client::Error>> {
    static SAID: AtomicBool = AtomicBool::new(false);
    if SAID.load(Ordering::SeqCst) || crate::store_package().is_some() {
        return None;
    }
    let said = if crate::portable::is_portable() {
        client::use_as_portable(&own_program().ok()?)
    } else {
        client::claim()
    };
    match said {
        Ok(_) | Err(client::Error::Io(_)) => {
            SAID.store(true, Ordering::SeqCst);
            said.ok().flatten().map(Ok)
        }
        Err(e) => Some(Err(e)),
    }
}

/// This program's path as the service has it in its index: through no link, and on the drive it really is on.
///
/// # Errors
///
/// When this program's own path can't be read.
fn own_program() -> io::Result<String> {
    let exe = std::env::current_exe()?;
    let real = into_text(fs::canonicalize(&exe).unwrap_or(exe));
    let short = real.strip_prefix(r"\\?\").filter(|rest| !rest.starts_with("UNC\\"));
    Ok(short.unwrap_or(&real).to_owned())
}

pub(crate) fn info() -> IndexInfo {
    use client::Error;
    let mut info = IndexInfo {
        app_version: glint_index::VERSION,
        ..Default::default()
    };
    if crate::portable::is_portable() {
        *ANOTHERS.lock().unwrap_or_else(PoisonError::into_inner) = Some(look_whose());
    }
    match introduced().unwrap_or_else(client::status) {
        Ok(status) => {
            info.state = IndexState::On;
            info.version = Some(status.version);
            info.volumes = status.volumes;
        }
        Err(Error::NoAccess) => info.state = IndexState::NoAccess,
        Err(Error::Untrusted(owner)) => {
            info.state = IndexState::Untrusted;
            info.error = Some(format!("The pipe is owned by {owner}"));
        }
        Err(e) => {
            info.state = if client::installed() {
                IndexState::Stopped
            } else {
                IndexState::Off
            };
            if !matches!(e, Error::NotRunning) {
                info.error = Some(e.to_string());
            }
        }
    }
    info
}

/// The instant search service's state, read on a blocking thread.
///
/// # Errors
///
/// When the blocking task that reads the service's state is cancelled or panics.
pub async fn index_status() -> Result<IndexInfo, JoinError> {
    spawn_blocking(info).await
}

/// How many items a saved search finds below `roots`, from the index (the sidebar's counts): up to
/// `max`, and whether there are more. None when the index doesn't cover them or doesn't run.
///
/// # Errors
///
/// When the blocking task that asks the service is cancelled or panics. A service that doesn't cover the roots, or
/// doesn't run, is `Ok(None)`.
pub async fn index_count(query: String, roots: Vec<String>, max: usize) -> Result<Option<(u64, bool)>, JoinError> {
    spawn_blocking(move || {
        use client::Event;
        let request = glint_index::proto::SearchRequest {
            query,
            roots,
            hidden: false,
            exclude: Vec::new(),
            max_results: Some(max.clamp(1, 100_000)),
            matching: glint_index::proto::SearchMatching::default(),
            answer: glint_index::proto::SearchAnswer {
                marks: false,
                count_only: true,
            },
        };
        let mut answer = None;
        let mut covered = false;
        let _ = client::search(&request, |event| {
            match event {
                Event::Plan { indexed, skipped } => {
                    covered = !indexed.is_empty() && skipped.is_empty();
                    return covered;
                }
                Event::Done { count, limited, .. } => answer = Some((count, limited)),
                Event::Hits(_) => {}
            }
            true
        });
        answer.filter(|_| covered)
    })
    .await
}

/// What instant search's service remembers of renames, moves and deletions.
pub use glint_index::proto::{HistoryAnswer, HistoryEvent, Kind as HistoryKind};
pub use glint_index::update::newer;

/// Why the service's history couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    /// The service is from before it kept history, and closes the connection.
    #[error("The instant search service is too old to keep history")]
    TooOld,
    /// The service isn't running.
    #[error("Instant search isn't running")]
    Off,
    /// The service couldn't be asked.
    #[error(transparent)]
    Service(client::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// What was renamed, moved and deleted on the drives instant search covers, newest first: since
/// `since` (ms), with `query` in a path, at most `max`.
///
/// # Errors
///
/// `TooOld` when the service is from before it kept history, `Off` when instant search isn't running, `Service` for any
/// other error from the service, and `Task` when the blocking task is cancelled or panics.
pub async fn index_history(query: String, since: f64, max: u32) -> Result<HistoryAnswer, HistoryError> {
    use glint_index::client::{Error, history};
    use glint_index::proto::HistoryRequest;
    spawn_blocking(move || {
        match history(&HistoryRequest {
            query,
            since: glint_model::num::saturating_i64(since),
            max,
        }) {
            Ok(answer) => Ok(answer),
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::UnexpectedEof => Err(HistoryError::TooOld),
            Err(Error::NotRunning) => Err(HistoryError::Off),
            Err(e) => Err(HistoryError::Service(e)),
        }
    })
    .await?
}

/// An item that isn't where it was, as instant search's service remembers it ([`elsewhere`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    /// Where it was.
    pub item: PathBuf,
    /// Where it is now. None in the Recycle Bin.
    pub now: Option<PathBuf>,
}

/// How long after a change the service has heard of it. Asked sooner, it would say where another item went that had the
/// name before.
const HEARD_BY: Duration = Duration::from_millis(500);

/// Where what was at `path` went when it, or a folder it was in, was renamed, moved or deleted in the last 30 days. None
/// when it is there, when it was deleted for good or moved to another drive, and where instant search isn't on.
pub async fn elsewhere(path: PathBuf) -> Option<Elsewhere> {
    use glint_index::client::history;
    let looking = spawn_blocking(move || {
        let request = glint_index::proto::HistoryRequest {
            query: outermost_gone(&path)?.to_str()?.to_owned(),
            since: 0,
            max: 10_000,
        };
        thread::sleep(HEARD_BY);
        followed(&path, &history(&request).ok()?.events, Path::exists)
    });
    looking.await.ok().flatten()
}

/// The outermost of `path` and the folders it was in that isn't there. None when it is there or its drive isn't, and on
/// another computer, which the service knows nothing of.
fn outermost_gone(path: &Path) -> Option<&Path> {
    if is_network_path(path.to_str()?) {
        return None;
    }
    let gone = path.ancestors().take_while(|at| !at.exists()).last()?;
    gone.parent().is_some().then_some(gone)
}

/// What `events`, newest first, say of `path`, or of a folder it was in: the newest that leads to where what was at `path`
/// `exists`, or else to the Recycle Bin.
fn followed(path: &Path, events: &[HistoryEvent], exists: impl Fn(&Path) -> bool) -> Option<Elsewhere> {
    let above = path.ancestors().filter_map(|at| Some((path_key(at.to_str()?), at)));
    let above: HashMap<String, &Path> = above.collect();
    let mut binned = None;
    for event in events.iter().filter(|event| !event.burst) {
        let Some(&item) = above.get(&path_key(&event.path)) else {
            continue;
        };
        // Deleted for good. What is older is of others that had its name.
        let Some(now) = event.now.as_deref().map(Path::new) else {
            break;
        };
        let is_binned = crate::recycle::in_bin(now);
        let found = Elsewhere {
            item: item.to_path_buf(),
            now: (!is_binned).then(|| now.to_path_buf()),
        };
        let there = |rest: &Path| now.components().chain(rest.components()).collect::<PathBuf>();
        if path.strip_prefix(item).is_ok_and(|rest| exists(&there(rest))) {
            return Some(found);
        }
        // It isn't in that folder: it went out of it before, which an older event tells.
        if is_binned {
            binned.get_or_insert(found);
        }
    }
    binned
}

/// A hit of the index as a search result, named by the last part of its path.
impl From<HitOf<PathBuf>> for Entry {
    fn from(hit: HitOf<PathBuf>) -> Entry {
        let name = hit.path.file_name().unwrap_or(hit.path.as_os_str()).to_os_string();
        Entry {
            name,
            path: Some(hit.path),
            dir: hit.dir,
            size: hit.size,
            modified: hit.modified,
            attrs: hit.attrs,
            ..Entry::default()
        }
    }
}

/// Every entry listed from the index, in a folder Windows keeps closed to this user: read-only, and
/// it can't be opened (Glint's own bit, which Windows doesn't use; `ATTR.closed` in the UI).
pub const CLOSED: u32 = 0x8000_0000;

/// What's right inside a folder Windows keeps this user out of, from the index (which the service
/// reads as the system): None when instant search is off, hasn't got the drive, or is from before it
/// could list folders.
pub(crate) fn listing(folder: &Path) -> Option<Vec<Entry>> {
    let hits = client::list_paths(folder).ok()?;
    Some(hits.into_iter().map(listed).collect())
}

/// An item of a closed folder as the folder's own listing has it, with no path of its own and no size for a folder,
/// which is measured apart.
fn listed(hit: HitOf<PathBuf>) -> Entry {
    let entry = Entry::from(hit);
    Entry {
        path: None,
        size: if entry.dir { 0 } else { entry.size },
        attrs: entry.attrs | CLOSED,
        ..entry
    }
}

/// Why the service's executable wasn't found next to the app.
#[derive(Debug, thiserror::Error)]
pub enum BundledError {
    /// This program's own path couldn't be read.
    #[error(transparent)]
    OwnPath(io::Error),
    /// The service's executable isn't next to the app.
    #[error("{}", crate::proc::missing(glint_index::Names::CURRENT.exe))]
    Missing,
}

/// The service executable that ships next to the app's own. A dev build (`cargo run -p glint` builds only the
/// app) also takes one from the other build profile's folder. Whatever this returns is installed as a
/// LocalSystem service (or run elevated to get into a folder), so release builds never look anywhere else.
///
/// # Errors
///
/// When this program's own path can't be read, or the service's executable isn't next to it.
pub(crate) fn bundled() -> Result<PathBuf, BundledError> {
    let exe = std::env::current_exe().map_err(BundledError::OwnPath)?;
    let service = exe.with_file_name(glint_index::Names::CURRENT.exe);
    if service.exists() {
        return Ok(service);
    }
    if cfg!(debug_assertions)
        && let Some(other) = ["..\\release", "..\\debug"]
            .iter()
            .map(|rel| exe.with_file_name(rel).join(glint_index::Names::CURRENT.exe))
            .find(|p| p.exists())
    {
        return Ok(other);
    }
    Err(BundledError::Missing)
}

/// Why a running service couldn't be updated without administrator approval.
#[derive(Debug, thiserror::Error)]
pub enum QuietUpdateError {
    /// This copy is portable, and the service is an installed Glint's.
    #[error(transparent)]
    Portable(#[from] OnlyAsks),
    /// The service couldn't be asked which version it runs.
    #[error(transparent)]
    Status(client::Error),
    /// The service runs this app's version or a newer one.
    #[error("the service runs {running}, which this app ({app}) doesn't update", app = glint_index::VERSION)]
    NotOlder {
        /// The version the service runs.
        running: String,
    },
    /// The service's executable isn't next to the app.
    #[error(transparent)]
    Bundled(#[from] BundledError),
    /// This build has no signature file next to its service's executable.
    #[error("this build has no signature for its service")]
    NoSignature(#[source] io::Error),
    /// The service's executable couldn't be read.
    #[error(transparent)]
    ReadExe(io::Error),
    /// The service couldn't be sent the update, or refused it.
    #[error(transparent)]
    Update(client::Error),
    /// The service didn't come back as the new version within two minutes.
    #[error(transparent)]
    Restart(client::Error),
    /// The service is from before it could update itself.
    #[error("the service ({running}) is from before it could update itself")]
    TooOld {
        /// The version the service runs.
        running: String,
    },
}

/// Updates a running service older than the app to the one that ships with it, without administrator
/// approval: the service takes it only with its signature from the release for the name it runs under
/// (update.rs in the index crate), so one under the former names gets the signature for those, and moves
/// to the current names as it updates. Err with why not when it can't that way (a service from before it
/// could, a build without the signature, or the service refused it), leaving the UAC route.
///
/// # Errors
///
/// When a portable copy finds an installed Glint's service, or the service can't be reached, isn't older than this app,
/// has no signature or executable to send here, refuses the update, or doesn't come back as the new version within two
/// minutes. The variant says which.
fn update_quietly() -> Result<(), QuietUpdateError> {
    may_change()?;
    let running = client::status().map_err(QuietUpdateError::Status)?.version;
    if !newer(glint_index::VERSION, &running) {
        return Err(QuietUpdateError::NotOlder { running });
    }
    let exe = bundled()?;
    let names = client::answering().map_err(QuietUpdateError::Status)?;
    let signature = fs::read_to_string(exe.with_file_name(names.signature)).map_err(QuietUpdateError::NoSignature)?;
    let bytes = fs::read(&exe).map_err(QuietUpdateError::ReadExe)?;
    match client::update(&bytes, &signature).map_err(QuietUpdateError::Update)? {
        Some(version) => client::wait_for_version(&version, Duration::from_secs(120))
            .map(drop)
            .map_err(QuietUpdateError::Restart),
        None => Err(QuietUpdateError::TooOld { running }),
    }
}

/// Updates an older service to this app's without administrator approval (`update_quietly`); rejects
/// with why not, for the UI to offer the UAC route instead.
///
/// # Errors
///
/// `Quiet` with why the service can't be updated that way, and `Task` when the blocking task is cancelled or
/// panics.
pub async fn index_update() -> Result<IndexInfo, UpdateError> {
    Ok(spawn_blocking(|| update_quietly().map(|()| info())).await??)
}

/// Why instant search couldn't be updated without administrator approval.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// The running service can't take this app's build by itself.
    #[error(transparent)]
    Quiet(#[from] QuietUpdateError),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Runs the service's program, which ships next to the app's, elevated with `run`. Windows gives an elevated process
/// none of the network drives this user connected, so one that is on another computer is copied to `temp` first.
///
/// # Errors
///
/// When the program isn't next to the app or can't be copied, and what `run` fails with.
fn elevated<E: From<BundledError> + From<ElevatedError>>(
    temp: &Path,
    run: impl FnOnce(&Path) -> Result<(), ElevatedError>,
) -> Result<(), E> {
    let service = bundled()?;
    if !on_other_computer(&into_text(service.clone())) {
        return Ok(run(&service)?);
    }
    let here = temp.join(glint_index::Names::CURRENT.exe);
    let copied = fs::create_dir_all(temp).and_then(|()| fs::copy(&service, &here));
    let ran = copied.map_err(ElevatedError::from).and_then(|_| run(&here));
    // What can't be deleted goes with the rest of the temp folder.
    let _ = fs::remove_file(&here);
    Ok(ran?)
}

/// Installs (or updates) and starts the service for this user, after the UAC prompt; an update goes
/// without the prompt when the service can take it by itself.
///
/// # Errors
///
/// `Portable` in a portable copy when the service is an installed Glint's, `NoProgram` when the service's executable is
/// missing next to the app, `Elevated` when installing it fails or the UAC prompt is declined
/// ([`EnableError::is_cancelled`]), and `Task` when the blocking task is cancelled or panics.
pub async fn index_enable(window: Window) -> Result<IndexInfo, EnableError> {
    may_change()?;
    let owner = window.hwnd().ok().map(|h| h.0 as isize);
    let temp = window.app_handle().path().temp_dir();
    spawn_blocking(move || {
        if update_quietly().is_ok() {
            return Ok(info());
        }
        let program = if crate::portable::is_portable() {
            Some(own_program().map_err(BundledError::OwnPath)?)
        } else {
            None
        };
        let by = match (crate::store_package(), &program) {
            (Some(family), _) => TurnedOnBy::Store(family),
            (None, Some(program)) => TurnedOnBy::Portable(program),
            (None, None) => TurnedOnBy::Installed,
        };
        elevated::<EnableError>(&temp, |service| client::enable(service, owner, by))?;
        Ok(info())
    })
    .await?
}

/// Why instant search couldn't be turned on.
#[derive(Debug, thiserror::Error)]
pub enum EnableError {
    /// This copy is portable, and the service is an installed Glint's.
    #[error(transparent)]
    Portable(#[from] OnlyAsks),
    /// The service's program wasn't found.
    #[error(transparent)]
    NoProgram(#[from] BundledError),
    /// The elevated installer failed, or the approval was declined.
    #[error(transparent)]
    Elevated(#[from] ElevatedError),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl EnableError {
    /// Whether the UAC prompt was declined, which the window passes over in silence.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Elevated(ElevatedError::Cancelled))
    }
}

/// Why instant search couldn't be turned off.
#[derive(Debug, thiserror::Error)]
pub enum DisableError {
    /// This copy is portable, and the service is an installed Glint's.
    #[error(transparent)]
    Portable(#[from] OnlyAsks),
    /// The service's program wasn't found.
    #[error(transparent)]
    NoProgram(#[from] BundledError),
    /// The elevated helper failed, or the approval was declined.
    #[error(transparent)]
    Elevated(#[from] ElevatedError),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Stops and removes the service and its index files, after the UAC prompt.
///
/// # Errors
///
/// `Portable` in a portable copy when the service is an installed Glint's, `NoProgram` when the service's executable is
/// missing next to the app, `Elevated` when the elevated run fails or the UAC prompt is declined, and `Task` when the
/// blocking task is cancelled or panics.
pub async fn index_disable(window: Window) -> Result<IndexInfo, DisableError> {
    may_change()?;
    let owner = window.hwnd().ok().map(|h| h.0 as isize);
    let temp = window.app_handle().path().temp_dir();
    spawn_blocking(move || {
        elevated::<DisableError>(&temp, |service| client::disable(service, owner))?;
        Ok(info())
    })
    .await?
}

/// What tests of this crate and of those above it say of the service on this PC.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::cell::Cell;

    thread_local! {
        /// Whether the service is an installed Glint's, for the calling thread. A test never looks at this PC's.
        static ANOTHERS: Cell<Option<bool>> = const { Cell::new(Some(true)) };
    }

    pub(super) fn is_anothers() -> Option<bool> {
        ANOTHERS.with(Cell::get)
    }

    /// Puts the service back to an installed Glint's when it goes.
    #[derive(Debug)]
    pub struct Pretended;

    impl Drop for Pretended {
        fn drop(&mut self) {
            ANOTHERS.with(|anothers| anothers.set(Some(true)));
        }
    }

    /// For the calling thread, no installed Glint turned instant search on, so that a portable copy may, until what
    /// this returns goes.
    #[must_use]
    pub fn without_an_installed_glint() -> Pretended {
        ANOTHERS.with(|anothers| anothers.set(Some(false)));
        Pretended
    }
}

/// `C:\dir\u{DC00}x\a\u{D800}b.txt`, whose folder and file names each hold an unpaired surrogate, which Windows allows
/// in a name and a `String` can't hold.
#[cfg(test)]
pub(crate) fn odd_path() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let wide = [
        units(r"C:\dir"),
        vec![0xDC00],
        units(r"x\a"),
        vec![0xD800],
        units("b.txt"),
    ]
    .concat();
    std::ffi::OsString::from_wide(&wide).into()
}

/// Hits for `items`, each a path and whether it is a folder, as the client reads them from the frame of WTF-8 that
/// the service sends an app asking for names as the disk has them.
#[cfg(test)]
pub(crate) fn answered(items: &[(PathBuf, bool)]) -> Vec<HitOf<PathBuf>> {
    use glint_index::{proto, wtf8::Wtf8Buf};
    use std::os::windows::ffi::OsStrExt;
    let mut frame = Vec::new();
    for (path, dir) in items {
        let name = Wtf8Buf::from_wide(&path.as_os_str().encode_wide().collect::<Vec<u16>>());
        proto::encode_hit_raw(&mut frame, name.as_bytes(), *dir, 0x20, 1, 2, 0);
    }
    proto::decode_path_hits(&frame).expect("a frame written as the service writes one")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something that was at `path`, and is at `now` if it is still there.
    fn event(kind: HistoryKind, path: &str, now: Option<&str>) -> HistoryEvent {
        HistoryEvent {
            time: 1,
            kind,
            dir: true,
            path: path.into(),
            to: None,
            was: None,
            now: now.map(str::to_owned),
            items: 0,
            burst: false,
        }
    }

    #[test]
    fn what_was_renamed_or_moved_is_followed_by_the_newest_that_is_known_of_it() {
        let moved = event(HistoryKind::Moved, "C:\\Work\\Plans", Some("C:\\Old\\Plans 2025"));
        let goes = |path: &str, events: &[HistoryEvent]| {
            let found = followed(Path::new(path), events, |at| !at.ends_with("gone.txt"));
            found.map(|there| (into_text(there.item), there.now.map(into_text)))
        };
        let there = Some(("C:\\Work\\Plans".to_owned(), Some("C:\\Old\\Plans 2025".to_owned())));
        let known = std::slice::from_ref(&moved);
        assert_eq!(goes("C:\\Work\\Plans", known), there);
        assert_eq!(
            goes("c:\\work\\PLANS\\deep\\a.txt", known).map(|(_, now)| now),
            there.map(|(_, now)| now)
        );
        assert_eq!(
            goes("C:\\Work\\Plans\\gone.txt", known),
            None,
            "it isn't in the folder any more"
        );
        assert_eq!(goes("C:\\Work\\Plans 2", known), None, "only the name begins alike");

        // Another one was made there since, and deleted.
        let namesake = event(HistoryKind::Deleted, "C:\\Work\\Plans", None);
        assert_eq!(goes("C:\\Work\\Plans", &[namesake, moved.clone()]), None);
        // It was deleted before the folder went.
        let inside = event(HistoryKind::Deleted, "C:\\Work\\Plans\\gone.txt", None);
        assert_eq!(goes("C:\\Work\\Plans\\gone.txt", &[moved.clone(), inside]), None);
        // Many deletions in it are counted together.
        let many = HistoryEvent {
            burst: true,
            ..event(HistoryKind::Deleted, "C:\\Work\\Plans", None)
        };
        assert!(goes("C:\\Work\\Plans", &[many, moved]).is_some());

        let binned = event(HistoryKind::Recycled, "C:\\Work", Some("C:\\$Recycle.Bin\\S-1\\$R12"));
        assert_eq!(
            goes("C:\\Work\\Plans\\gone.txt", &[binned]),
            Some(("C:\\Work".to_owned(), None))
        );
    }

    #[test]
    fn an_item_that_had_the_name_before_is_not_what_went_with_its_folder() {
        let events = |parent: Option<&str>| {
            [
                event(HistoryKind::Renamed, "C:\\Work", parent),
                event(HistoryKind::Moved, "C:\\Work\\Plans", Some("C:\\Old\\Plans")),
            ]
        };
        let goes = |events: &[HistoryEvent], there: &[&str]| {
            let exists = |at: &Path| there.iter().any(|there| at == Path::new(there));
            followed(Path::new("C:\\Work\\Plans"), events, exists).and_then(|there| there.now)
        };
        let (old, new) = ("C:\\Old\\Plans", "C:\\Work 2\\Plans");
        assert_eq!(
            goes(&events(Some("C:\\Work 2")), &[old, new]),
            Some("C:\\Work 2".into())
        );
        // It is the one that went, before its folder had another name.
        assert_eq!(goes(&events(Some("C:\\Work 2")), &[old]), Some(old.into()));
        assert_eq!(goes(&events(None), &[old]), None, "its folder was deleted for good");
        let bin = "C:\\$Recycle.Bin\\S-1\\$R12";
        let in_bin = format!("{bin}\\Plans");
        assert_eq!(
            goes(&events(Some(bin)), &[old, &in_bin]),
            None,
            "it is in the Recycle Bin"
        );
        assert_eq!(goes(&events(Some(bin)), &[old]), Some(old.into()));
    }

    #[test]
    fn the_folder_that_went_is_the_outermost_that_is_gone() {
        let scratch = crate::testing::Scratch::new("elsewhere");
        let gone = scratch.path().join("a").join("b");
        assert_eq!(outermost_gone(&gone), gone.parent());
        assert_eq!(outermost_gone(scratch.path()), None);
        assert_eq!(outermost_gone(Path::new("\\\\nas\\share\\a")), None);
    }

    #[test]
    fn the_update_errors_say_what_they_said_as_text() {
        let os = || io::Error::other("Access is denied.");
        let missing = "glint-index.exe is missing next to the app; reinstall the app";
        assert_eq!(BundledError::Missing.to_string(), missing);
        assert_eq!(BundledError::OwnPath(os()).to_string(), "Access is denied.");
        assert_eq!(DisableError::NoProgram(BundledError::Missing).to_string(), missing);
        let running = || "0.20.0".to_string();
        let said = [
            (QuietUpdateError::Bundled(BundledError::Missing), missing.to_string()),
            (
                QuietUpdateError::NotOlder { running: running() },
                format!(
                    "the service runs 0.20.0, which this app ({}) doesn't update",
                    glint_index::VERSION
                ),
            ),
            (
                QuietUpdateError::NoSignature(os()),
                "this build has no signature for its service".to_string(),
            ),
            (QuietUpdateError::ReadExe(os()), "Access is denied.".to_string()),
            (
                QuietUpdateError::TooOld { running: running() },
                "the service (0.20.0) is from before it could update itself".to_string(),
            ),
        ];
        for (error, text) in said {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn a_hit_whose_name_is_not_unicode_is_an_entry_with_every_unit() {
        let path = odd_path();
        let hits = answered(&[(path.clone(), false)]);
        let entry = hits.into_iter().map(Entry::from).next().expect("one hit");
        assert_eq!(entry.name.as_os_str(), path.file_name().expect("a file name"));
        assert_eq!(entry.path, Some(path));
        assert_eq!(
            (entry.dir, entry.attrs, entry.size, entry.modified),
            (false, 0x20, 1, 2)
        );
    }

    #[test]
    fn a_closed_folder_lists_names_that_are_not_unicode_with_every_unit() {
        let file = odd_path();
        let folder = file.parent().expect("a folder").to_path_buf();
        let listed: Vec<Entry> = answered(&[(folder.clone(), true), (file.clone(), false)])
            .into_iter()
            .map(listed)
            .collect();
        let names: Vec<_> = listed.iter().map(|e| e.name.as_os_str()).collect();
        assert_eq!(names, [folder.file_name().unwrap(), file.file_name().unwrap()]);
        // Each comes without a path and closed, and a folder without its size.
        let rest: Vec<_> = listed.iter().map(|e| (e.path.is_none(), e.attrs, e.size)).collect();
        assert_eq!(rest, [(true, 0x20 | CLOSED, 0), (true, 0x20 | CLOSED, 1)]);
    }

    /// A portable copy leaves the service of an installed Glint to that one, whatever asks it to change the service,
    /// and says so in the interface's language.
    #[test]
    fn a_portable_copy_may_not_change_the_service_of_an_installed_one() {
        use crate::host::async_runtime::block_on;
        use glint_model::i18n::{Language, speaking};
        assert!(may_change().is_ok(), "any other copy may");
        let _pretended = crate::portable::testing::as_portable(r"E:\Glint");
        let alone = testing::without_an_installed_glint();
        assert!(may_change().is_ok(), "a portable one may too, when there is no other's");
        drop(alone);
        let refused = may_change().expect_err("a portable one may not");
        assert_eq!(refused.to_string(), ONLY_ASKS);
        assert_eq!(EnableError::from(OnlyAsks).to_string(), ONLY_ASKS);
        let said = speaking(Language::Pseudo, || refused.to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");

        // Each of the ways to change it asks first. No service's program is beside the tests', so that one that didn't
        // would still change nothing.
        assert!(matches!(update_quietly(), Err(QuietUpdateError::Portable(_))));
        let app = crate::host::AppHandle::new(|_| {}, |_| {}, |_| {});
        let window = || Window::new(app.clone(), "test", 0, || 1.);
        assert!(matches!(
            block_on(index_enable(window())),
            Err(EnableError::Portable(_))
        ));
        assert!(matches!(
            block_on(index_disable(window())),
            Err(DisableError::Portable(_))
        ));
    }

    /// That the service's program is missing is said in the interface's language, by its name.
    #[test]
    fn a_missing_service_program_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || BundledError::Missing.to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert!(said.contains(glint_index::Names::CURRENT.exe), "{said}");
    }
}
