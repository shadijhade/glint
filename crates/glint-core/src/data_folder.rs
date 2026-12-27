//! Where Glint keeps what it saves. That is the person's `AppData` folders, unless they chose another folder in
//! Settings (#126), as on a PC whose C: is put back as it was at every start.
//!
//! A chosen folder has in one what the two usual ones have apart, as the `data` folder of a portable copy has, so
//! either can stand in for the other. A small file says which folder it is (`home`). A portable copy keeps its data
//! beside it, and the Microsoft Store's has `AppData` folders that only it sees: neither has a say here.
//!
//! The data is copied to a new place in two goes (`copying`). The first runs while Glint does, and takes what time it
//! needs. Then Glint starts again, and before it reads anything, [`finish_move`] copies what has changed meanwhile and
//! has the new place be the one in use. Until then that is the old one, so whatever goes wrong leaves everything as it
//! was.

use crate::fsx::on_other_computer;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::{said, shell, spawn_or_note};
use glint_model::english;
use glint_model::paths::into_text;
use home::{Home, STATE, Step};
use serde::{Deserialize, Serialize};
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

mod copying;
mod home;
mod lock;
mod uninstall;

pub use lock::{Hold, held_elsewhere, hold};
pub(crate) use lock::{LOCK, take};
pub(crate) use uninstall::cli;

/// Where the data is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// In the person's `AppData` folders, `%APPDATA%` and `%LOCALAPPDATA%`.
    #[default]
    Usual,
    /// In a folder that the person chose.
    Chosen(PathBuf),
}

/// Why the data can't go somewhere, or didn't, in words in the interface's language.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// This copy of Glint has no say in where its data is.
    #[error("{}", said(english!("This Glint keeps its data where it is."), &[]))]
    Fixed,
    /// It is there already.
    #[error("{}", said(english!("Glint's data is in this folder already."), &[]))]
    Same,
    /// The folder is in one that Glint's data is in, or has that one in it.
    #[error("{}", said(english!("This folder is in the one with Glint's data, or the other way round. Choose another folder."), &[]))]
    Nested,
    /// Scoop puts each version of Glint in a new folder and deletes the old one.
    #[error("{}", said(english!("Scoop deletes this folder when it updates Glint. Choose another folder."), &[]))]
    Scoops,
    /// The folder's name can't be written down, as it isn't valid Unicode.
    #[error("{}", said(english!("Glint can't save the name of this folder. Choose another folder."), &[]))]
    Unnamable,
    /// The folder for the data in the one that was picked has other things in it.
    #[error("{}", said(english!("The folder “{folder}” in there has other files in it. Choose another folder."), &[("folder", home::NAME)]))]
    Occupied,
    /// Another Glint has the folder open: a portable one, or one on another PC.
    #[error("{}", said(english!("Another Glint is using the data in this folder."), &[]))]
    InUse,
    /// What was to be used isn't there any more.
    #[error("{}", said(english!("The folder isn't there any more, or has no data of Glint's in it."), &[]))]
    Gone,
    /// A folder couldn't be read.
    #[error("{}", said(english!("Couldn't read “{path}”: {error}"), &[("path", .path.as_str()), ("error", &crate::fsx::words(.error))]))]
    Unread {
        /// The folder's path.
        path: String,
        /// Why.
        error: io::Error,
    },
    /// An item couldn't be copied.
    #[error("{}", said(english!("Couldn't copy {name}: {error}"), &[("name", .path.as_str()), ("error", &crate::fsx::words(.error))]))]
    Uncopied {
        /// The item's path.
        path: String,
        /// Why.
        error: io::Error,
    },
    /// An item couldn't be deleted.
    #[error("{}", said(english!("Couldn't delete “{path}”: {error}"), &[("path", .path.as_str()), ("error", &crate::fsx::words(.error))]))]
    Undeleted {
        /// The item's path.
        path: String,
        /// Why.
        error: io::Error,
    },
    /// Where the data is couldn't be written down.
    #[error("{}", said(english!("Glint couldn't write down where its data is: {error}"), &[("error", &crate::fsx::words(.0))]))]
    Unwritten(io::Error),
    /// Windows didn't move something to the Recycle Bin.
    #[error(transparent)]
    Recycle(#[from] shell::Error),
    /// The person stopped it.
    #[error("{}", said(english!("Cancelled"), &[]))]
    Cancelled,
    /// The work ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl Error {
    /// That the item at `path` couldn't be copied, or written, because of `error`.
    fn uncopied(path: &Path, error: io::Error) -> Self {
        Self::Uncopied {
            path: into_text(path),
            error,
        }
    }
}

/// What it is to have the data somewhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Where it would be: the folder that was picked, or one of its own in there.
    pub to: Place,
    /// Whether there is data of Glint's already. It can be used, or the data copied in its place.
    pub has_data: bool,
    /// Whether that is what the last move left there: this same data, as it was then.
    pub is_old: bool,
    /// Whether what is there now can go to the Recycle Bin. It is deleted for good otherwise.
    pub has_bin: bool,
    /// The bytes to copy. None when the folder with the data can't be found: there is nothing to copy then.
    pub bytes: Option<u64>,
    /// The bytes free there. None when Windows doesn't say.
    pub free: Option<u64>,
}

impl Plan {
    /// Whether there is room for a copy.
    #[must_use]
    pub fn fits(&self) -> bool {
        self.bytes.zip(self.free).is_none_or(|(bytes, free)| free >= bytes)
    }
}

/// What is still to come of a move.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moves {
    /// Where the data is once Glint has started again.
    pub next: Option<Place>,
    /// Where it was before the last one, and still is as well.
    pub left: Option<Place>,
}

/// A move that this start had to finish.
#[derive(Debug)]
pub struct Finished {
    /// Where the data was to go.
    pub to: Place,
    /// Whether it is there now. If not, it is where it was.
    pub result: Result<(), Error>,
    /// Where it was before and still is as well. None when it wasn't copied from there.
    pub left: Option<Place>,
}

/// The data's place in this run, which stays the same until it ends.
#[derive(Debug)]
struct Known {
    place: Place,
    /// Whether the data is there. Its drive can be unplugged, or its server off.
    is_there: bool,
}

impl Known {
    const USUAL: Self = Self {
        place: Place::Usual,
        is_there: true,
    };

    /// What is written down, for the whole run.
    fn read() -> Self {
        match own_home().map(|home| home.read().place) {
            Some(Place::Chosen(folder)) => Self {
                is_there: is_there(&folder),
                place: Place::Chosen(folder),
            },
            _ => Self::USUAL,
        }
    }
}

/// The folders of this copy, to go by and to change. The tests neither go by what the person who runs them chose nor
/// change it, so they have none.
fn own_home() -> Option<Home> {
    if cfg!(any(test, feature = "test-support")) {
        None
    } else {
        Home::of_this_copy()
    }
}

fn known() -> &'static Known {
    // Process-wide, as what was read from one place must go back to it.
    static KNOWN: OnceLock<Known> = OnceLock::new();
    #[cfg(any(test, feature = "test-support"))]
    if let Some(known) = testing::current() {
        return known;
    }
    KNOWN.get_or_init(Known::read)
}

/// The folder that the person chose for the data. None when it is in the usual ones, and for a portable copy.
#[must_use]
pub fn chosen() -> Option<&'static Path> {
    match &known().place {
        Place::Chosen(folder) => Some(folder),
        Place::Usual => None,
    }
}

/// The folder that stands for `place`. Of the two usual ones, that is the one with the settings. None when Windows
/// doesn't name it.
#[must_use]
pub fn folder_of(place: &Place) -> Option<PathBuf> {
    match place {
        Place::Usual => Home::of_this_copy().map(|home| home.roaming),
        Place::Chosen(folder) => Some(folder.clone()),
    }
}

/// Whether the folder with the data couldn't be found when Glint started: this run then has no data folder at all.
#[must_use]
pub fn is_missing() -> bool {
    !known().is_there
}

/// Whether this copy lets the person say where its data is.
#[must_use]
pub fn can_change() -> bool {
    Home::of_this_copy().is_some()
}

/// How long a server is waited for, which may never answer.
const SERVER_PATIENCE: Duration = Duration::from_secs(5);

/// Whether the data is in `folder`. An empty folder of that name can be another drive's that has its letter now.
fn is_there(folder: &Path) -> bool {
    let is_remote = on_other_computer(&into_text(folder));
    let files = [LOCK, STATE].map(|file| folder.join(file));
    let look = move || files.iter().any(|file| file.exists());
    if !is_remote {
        return look();
    }
    let (tell, told) = mpsc::channel();
    spawn_or_note("data-folder", move || {
        let _ = tell.send(look());
    });
    told.recv_timeout(SERVER_PATIENCE).unwrap_or(false)
}

/// How long a start with Windows waits for the folder. Drives and servers can be later than the sign-in.
const SIGN_IN_PATIENCE: Duration = Duration::from_secs(90);

/// Waits until the folder with the data is there, as a start with Windows does before anything reads it. Not once
/// `is_called` says that somebody wants to see Glint.
pub fn wait_for_it(is_called: impl Fn() -> bool) {
    let Some(Place::Chosen(folder)) = own_home().map(|home| home.read().place) else {
        return;
    };
    let start = Instant::now();
    while !is_called() && !is_there(&folder) && start.elapsed() < SIGN_IN_PATIENCE {
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The usual folders while the data is in a chosen one. What says so is there, and what was there before can be as
/// well.
pub(crate) fn usual_folders() -> Vec<PathBuf> {
    chosen()
        .and_then(|_| Home::of_this_copy())
        .map_or_else(Vec::new, |home| vec![home.roaming, home.local])
}

/// The move that this start had to finish.
static FINISHED: OnceLock<Finished> = OnceLock::new();

/// Finishes the move that the last run began, if it began one. Every start does this before it reads any data, but for
/// a further window, whose Glint still runs.
pub fn finish_move() {
    if let Some(finished) = own_home().and_then(|home| home.finish()) {
        let _ = FINISHED.set(finished);
    }
}

/// The move that this start had to finish. None when there was none.
pub fn finished_move() -> Option<&'static Finished> {
    FINISHED.get()
}

/// What is still to come of a move.
///
/// # Errors
///
/// When the work gives no answer.
pub async fn moves() -> Result<Moves, Error> {
    of_home(|home| {
        let entry = home.read();
        Ok(Moves {
            next: entry.next.map(|next| next.place),
            left: entry.left.filter(|left| home.has_data(left)),
        })
    })
    .await
}

/// What it is to have the data in the place `picked`.
///
/// # Errors
///
/// When it can't be there, or can't be read.
pub async fn plan(picked: Place) -> Result<Plan, Error> {
    of_home(move |home| home.plan(&home.read().place, picked, scoops_folder().as_deref())).await
}

/// Copies the data to the place of `plan`, where the next start uses it from then on. What data is there goes away
/// before that. `progress` hears how many bytes are copied, and `stop` ends it.
///
/// # Errors
///
/// When it was stopped, or the data can't be copied. Nothing of the copy stays there then.
pub async fn copy(plan: Plan, stop: Arc<AtomicBool>, progress: Channel<u64>) -> Result<(), Error> {
    of_home(move |home| {
        home.begin(&plan.to, plan.has_data, &|bytes| {
            let _ = progress.send(bytes);
            if stop.load(Ordering::Relaxed) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
    })
    .await
}

/// Has the next start use the data that is at `place`, as it is there. The data of this run stays where it is.
///
/// # Errors
///
/// When that can't be written down.
pub async fn use_data_at(place: Place) -> Result<(), Error> {
    of_home(move |home| {
        home.call_off()?;
        home.go_to(&place, Step::Found)
    })
    .await
}

/// Leaves the data where it is after all: the next start finishes no move, and nothing of a copy stays.
///
/// # Errors
///
/// When that can't be written down.
pub async fn call_off() -> Result<(), Error> {
    of_home(Home::call_off).await
}

/// Takes the data away where it was before the last move: to the Recycle Bin, or for good where Windows has none.
///
/// # Errors
///
/// When it can't be taken away, or that can't be written down.
pub async fn delete_left() -> Result<(), Error> {
    of_home(Home::delete_left).await
}

/// Does `work` with what this copy knows of its folders, off the caller's thread.
///
/// # Errors
///
/// When this copy has no say in where its data is, and any error of `work`.
async fn of_home<T: Send + 'static>(work: impl FnOnce(&Home) -> Result<T, Error> + Send + 'static) -> Result<T, Error> {
    spawn_blocking(move || work(&own_home().ok_or(Error::Fixed)?)).await?
}

/// The folder that Scoop replaces when it updates this copy. None for any other copy.
fn scoops_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let is_scoops = crate::portable::looked_after(&exe) && !crate::installed_by_setup();
    is_scoops.then(|| exe.parent().map(Path::to_path_buf))?
}

/// A chosen folder for tests, which go by none.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{Known, Place};
    use std::cell::Cell;
    use std::path::Path;

    thread_local! {
        /// Where the calling thread's data is, while a test says so.
        static AT: Cell<Option<&'static Known>> = const { Cell::new(None) };
    }

    pub(super) fn current() -> Option<&'static Known> {
        AT.with(Cell::get)
    }

    /// Puts the place back as it is when it goes.
    #[derive(Debug)]
    pub struct Pretended;

    impl Drop for Pretended {
        fn drop(&mut self) {
            AT.with(|at| at.set(None));
        }
    }

    /// For the calling thread, the person chose `folder`, where the data is or `is_there` says that it isn't, until
    /// what this returns goes.
    #[must_use]
    pub fn as_chosen(folder: impl AsRef<Path>, is_there: bool) -> Pretended {
        let known = Known {
            place: Place::Chosen(folder.as_ref().to_path_buf()),
            is_there,
        };
        // It lives as long as the test's process, as the program's own does.
        AT.with(|at| at.set(Some(Box::leak(Box::new(known)))));
        Pretended
    }
}

#[cfg(test)]
mod tests;
